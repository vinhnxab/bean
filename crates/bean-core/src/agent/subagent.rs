//! Điều phối sub-agent (S3) — cài đặt duy nhất của
//! [`SubagentRunner`](bean_tools::SubagentRunner).
//!
//! # Mô hình "một Manager, nhiều worker phẳng"
//!
//! Router dựng [`SubagentDispatcher`] **cho mỗi run** (snapshot config + io + cancel
//! của run đó) rồi truyền qua [`RunTurnArgs::subagents`]. Tool `spawn_agent` đọc nó
//! từ [`ToolCtx`] và gọi [`SubagentDispatcher::run`], chạy agent con **đồng bộ với
//! Manager** (tool call của Manager hoàn tất khi agent con xong).
//!
//! # Ràng buộc đã chốt (Plan.md mục 2b/3/4)
//!
//! * **Fail-closed theo role:** role không tồn tại trong `[[roles]]` ⇒ báo cáo
//!   `status = "error"`, không bao giờ rơi về unrestricted.
//! * **Không lồng nhau (v1):** run của agent con nhận `subagents: None` —
//!   `spawn_agent` trong agent con trả lỗi rõ ràng cho model tự điều chỉnh.
//! * **Ngân sách theo role (M21.7):** vòng lặp ghi usage với `RolePermissions.role`
//!   của agent con làm khoá — dispatcher không tự đếm token.
//! * **Confirm của agent con forward lên parent:** kèm tiền tố `[subagent {role}]`
//!   để người dùng biết ai đang xin duyệt; scheduler background vẫn auto-deny như
//!   mọi run nền (mục 14).
//! * Lỗi infra (store/lỗi vòng lặp) **không** làm hỏng run của Manager: chúng trở
//!   thành báo cáo `status = "error"`; chỉ lỗi không dựng nổi báo cáo mới là `Err`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use bean_llm::LlmProvider;

/// (M40/D37) Resolve cặp **(provider, `[llm]` hiệu lực)** chuyên trách theo role cho
/// agent con: nhận snapshot config + tên role, trả provider của role nếu `[[roles]]`
/// khai `provider`/`model`, kèm config đã apply profile để usage/budget/max_tokens
/// ghi đúng model đang chạy. `None` ⇒ agent con kế thừa provider của Manager như
/// trước. Router tự đóng gói (`Arc<dyn Fn>` đóng `self.clone()`) — dispatcher không
/// biết gì về Router.
pub(crate) type RoleLlmResolver = Arc<
    dyn Fn(&Config, &str) -> Option<(Arc<dyn LlmProvider>, bean_types::config::LlmConfig)>
        + Send
        + Sync,
>;
use bean_security::audit::AuditLog;
use bean_security::checkpoint::CheckpointStore;
use bean_security::policy::SessionPolicy;
use bean_tools::{AlertSink, SubagentReport, SubagentRequest, SubagentRunner, ToolRegistry};
use bean_types::{Config, PlanStep, Risk, SessionId};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use super::{AgentError, EndReason, RunTurnArgs, run_turn_outcome};
use crate::run_io::{ConfirmAsk, Decision, RunIo};
use crate::store::Store;

/// Giá trị `channel` của session agent con — giúp UI/lọc phân biệt với `web`,
/// `telegram`, `cli` mà không cần cột riêng.
pub const SUBAGENT_CHANNEL: &str = "subagent";

/// Trần ký tự của đoạn task lấy làm tiêu đề session agent con.
const TITLE_TASK_CHARS: usize = 60;

/// Số agent con tối đa chạy đồng thời trong một lượt Manager — tránh việc model
/// spawn chục worker cùng lúc gây quá tải store/LLM.
pub(crate) const MAX_CONCURRENT_SUBAGENTS: usize = 4;

/// Dispatcher sub-agent — phụ thuộc dài hạn của Manager + ngữ cảnh riêng của run.
pub(crate) struct SubagentDispatcher {
    /// Store dùng chung với Manager: agent con có session riêng trong cùng DB.
    store: Arc<dyn Store>,
    /// Provider LLM hiện tại của run (đã hot-swap — clone ngay trước khi chạy).
    llm: Arc<dyn LlmProvider>,
    /// Registry tool dùng chung; tool nào agent con **thấy** do quyền role quyết
    /// định ở tầng lọc payload, không phải registry riêng.
    registry: Arc<ToolRegistry>,
    /// Snapshot config của run — role và quyền đọc từ đây, không đọc `RwLock` nữa.
    config: Config,
    audit: Option<Arc<AuditLog>>,
    /// Index skill progressive-disclosure của run.
    skills_index: String,
    alerts: Option<Arc<dyn AlertSink>>,
    checkpoints: Option<Arc<CheckpointStore>>,
    /// Io của run Manager — agent con forward confirm và hành vi background từ đây.
    parent_io: Arc<dyn RunIo>,
    /// Chat gốc của Manager: session agent con gắn vào cùng chat để UI nhóm lại.
    parent_chat_id: String,
    /// (D32) Policy "cho phép trong phiên" của phiên Manager — dùng chung Arc với cha
    /// để allow của người dùng phủ xuống agent con (một "phiên" theo nghĩa user là
    /// hội thoại, worker chỉ là chi tiết cài đặt). Dangerous/deny-list/untrusted
    /// VẪN hỏi lại như thường vì rule đó nằm trong `decide()`, không phải trong set.
    parent_policy: Arc<SessionPolicy>,
    /// (D30) Plan mode kế thừa từ lượt Manager: agent con bị chặn ghi như cha —
    /// nếu không, `spawn_agent` (Safe) sẽ trở thành đường vòng qua gate của Manager.
    plan_mode: bool,
    /// Semaphore giới hạn số agent con chạy đồng thời trong lượt này.
    semaphore: Arc<Semaphore>,
    /// (M40/D37) Resolver provider chuyên trách theo role — agent con được spawn với
    /// model của role mình thay vì luôn dùng model của Manager. `None` (test/CLI)
    /// ⇒ giữ hành vi cũ.
    role_llm: Option<RoleLlmResolver>,
}

/// Tham số khởi tạo [`SubagentDispatcher`] — gom vào struct để tránh
/// `clippy::too_many_arguments` (quy tắc 0.8 AGENTS.md).
pub(crate) struct SubagentDispatcherParams {
    pub store: Arc<dyn Store>,
    pub llm: Arc<dyn LlmProvider>,
    pub registry: Arc<ToolRegistry>,
    pub config: Config,
    pub audit: Option<Arc<AuditLog>>,
    pub skills_index: String,
    pub alerts: Option<Arc<dyn AlertSink>>,
    pub checkpoints: Option<Arc<CheckpointStore>>,
    pub parent_io: Arc<dyn RunIo>,
    pub parent_chat_id: String,
    pub plan_mode: bool,
    pub parent_policy: Arc<SessionPolicy>,
    pub max_concurrent_subagents: usize,
    pub role_llm: Option<RoleLlmResolver>,
}

impl SubagentDispatcher {
    /// Dựng dispatcher cho **một run** — chỉ Router gọi (đóng gói như `RouterIo`).
    pub(crate) fn new(params: SubagentDispatcherParams) -> Self {
        Self {
            store: params.store,
            llm: params.llm,
            registry: params.registry,
            config: params.config,
            audit: params.audit,
            skills_index: params.skills_index,
            alerts: params.alerts,
            checkpoints: params.checkpoints,
            parent_io: params.parent_io,
            parent_chat_id: params.parent_chat_id,
            plan_mode: params.plan_mode,
            parent_policy: params.parent_policy,
            semaphore: Arc::new(Semaphore::new(params.max_concurrent_subagents)),
            role_llm: params.role_llm,
        }
    }
}

#[async_trait]
impl SubagentRunner for SubagentDispatcher {
    async fn run(
        &self,
        request: SubagentRequest,
        cancel: CancellationToken,
    ) -> Result<SubagentReport, String> {
        // Giới hạn số agent con chạy đồng thời; chờ permit trước khi vào vòng lặp.
        let _permit = self.semaphore.acquire().await.map_err(|error| {
            format!("semaphore agent con bị đóng trước khi có thể chạy: {error}")
        })?;
        // (a) Role phải tồn tại trong [[roles]] — fail-closed kể cả khi RBAC tắt
        // (tắt RBAC không có nghĩa cho phép bịa role tuỳ ý).
        let Some(_) = self.config.role(&request.role) else {
            return Ok(report_error(
                format!(
                    "role `{}` không tồn tại trong `[[roles]]` — hãy dùng một role đã khai báo",
                    request.role
                ),
                None,
            ));
        };
        // (b) Quyền của agent con resolve ở **một điểm** trong bean-types.
        let Some(mut permissions) = self.config.permissions_for_role(&request.role) else {
            return Ok(report_error(
                format!(
                    "role `{}` không map được sang quyền — từ chối (fail-closed)",
                    request.role
                ),
                None,
            ));
        };
        // (D30) Kế thừa plan mode của Manager: `spawn_agent` là `Safe` nên đi qua
        // gate của Manager — nếu agent con không bị khóa cùng cha, Manager ở plan
        // mode có thể thuê agent con ghi file thay mình, gate thành hình thức.
        permissions.plan_mode = self.plan_mode;

        // (c) Session riêng cho agent con, gắn vào cùng chat với Manager.
        let title = format!("subagent {}: {}", request.role, summarize(&request.task));
        let child_session = self
            .store
            .create_session(
                SUBAGENT_CHANNEL,
                &self.parent_chat_id,
                &format!("subagent:{}", request.role),
                &title,
            )
            .await
            .map_err(|error| format!("tạo session cho agent con thất bại: {error}"))?;

        // (d) Huỷ Manager ⇒ huỷ agent con; agent con không huỷ ngược Manager.
        let child_cancel = cancel.child_token();
        let io: Arc<dyn RunIo> = Arc::new(SubagentIo {
            parent: self.parent_io.clone(),
            role: request.role.clone(),
            cancel: child_cancel.clone(),
            text_label_pending: AtomicBool::new(true),
            reasoning_label_pending: AtomicBool::new(true),
        });
        // (S5) Báo Router biết agent con đang chạy để HUB hiện node `Working` đúng
        // role — run của agent con không qua hàng đợi nên không thể suy ra từ danh
        // sách run. Guard gọi `on_subagent_end` khi drop, bắt buộc vì nhánh timeout
        // của `spawn_agent` drop future giữa chừng: một lời gọi "end" đặt sau
        // `.await` sẽ không bao giờ chạy, node kẹt `Working` vĩnh viễn.
        io.on_subagent_start(&request.role);
        let _active_guard = SubagentActiveGuard {
            io: io.clone(),
            role: request.role.clone(),
        };
        // (e) (D32) Agent con **dùng chung** policy "cho phép trong phiên" với Manager:
        // allow của người dùng trên phiên cha phải phủ xuống worker, nếu không mỗi lần
        // spawn đều hỏi lại mọi tool Confirm. Số phận an toàn không đổi: Dangerous,
        // deny-list và untrusted-invalidation vẫn hỏi lại vì chúng là rule của
        // `decide()`, không nằm trong set allow của policy.

        // (f) Chạy vòng lặp của agent con; `subagents: None` = cấm spawn lồng v1.
        // (M40/D37) Agent con dùng provider chuyên trách theo role của chính nó
        // (nếu `[[roles]]` khai `provider`/`model`), fallback về provider của Manager.
        // (M40/D37) Agent con dùng provider của role mình; đổi cả `[llm]` theo profile
        // của role để usage/model-budget/max_tokens khớp provider đang chạy. Role
        // không khai gì ⇒ kế thừa provider + config llm của Manager (D37.4).
        let mut config = self.config.clone();
        let llm = match self
            .role_llm
            .as_ref()
            .and_then(|resolve| resolve(&config, &request.role))
        {
            Some((provider, effective_llm)) => {
                config.llm = effective_llm;
                provider
            }
            None => self.llm.clone(),
        };
        let result = run_turn_outcome(RunTurnArgs {
            store: self.store.as_ref(),
            registry: self.registry.as_ref(),
            llm: llm.as_ref(),
            config: &config,
            session: child_session,
            user_text: request.task,
            user_image: None,
            io,
            cancel: child_cancel,
            session_policy: Some(self.parent_policy.clone()),
            audit: self.audit.clone(),
            channel: SUBAGENT_CHANNEL,
            skills_index: &self.skills_index,
            permissions: &permissions,
            project: &request.project,
            alerts: self.alerts.clone(),
            checkpoints: self.checkpoints.clone(),
            subagents: None,
        })
        .await;

        // (g) Map kết quả thành báo cáo chuẩn hoá — Err chỉ khi không dựng nổi báo cáo.
        match result {
            Ok(outcome) => {
                let status = match outcome.ended {
                    EndReason::Final | EndReason::EmptyResponse => "done",
                    EndReason::MaxSteps => "max_steps",
                    EndReason::BudgetExceeded => "budget_exceeded",
                };
                Ok(SubagentReport {
                    status: status.to_string(),
                    summary: outcome.text,
                    risks: outcome.risks,
                    session_id: Some(child_session.get()),
                })
            }
            Err(AgentError::Cancelled) => Ok(SubagentReport {
                status: "cancelled".to_string(),
                summary: "[agent con bị huỷ]".to_string(),
                risks: Vec::new(),
                session_id: Some(child_session.get()),
            }),
            Err(error) => {
                tracing::warn!(
                    role = %request.role,
                    session_id = child_session.get(),
                    error = %error,
                    "run agent con thất bại"
                );
                Ok(report_error(error.to_string(), Some(child_session)))
            }
        }
    }
}

/// Báo cáo lỗi chuẩn hoá — Manager đọc được, vòng lặp không vỡ.
fn report_error(message: String, session_id: Option<SessionId>) -> SubagentReport {
    SubagentReport {
        status: "error".to_string(),
        summary: message,
        risks: Vec::new(),
        session_id: session_id.map(SessionId::get),
    }
}

/// Tiêu đề session: đoạn đầu của task, cắt ở ranh giới ký tự (mục 22.9).
fn summarize(task: &str) -> String {
    let trimmed = task.trim();
    let mut end = TITLE_TASK_CHARS;
    while !trimmed.is_char_boundary(end.min(trimmed.len())) {
        end -= 1;
    }
    let head = &trimmed[..end.min(trimmed.len())];
    let mut title = head.replace(['\n', '\r'], " ");
    if trimmed.chars().count() > TITLE_TASK_CHARS {
        title.push('…');
    }
    title
}

/// Io của agent con: forward tiến trình (text, tool start/end) lên parent với
/// tiền tố `[subagent {role}]` để UI phân biệt hoạt động của worker so với Manager.
/// Confirm và hành vi background cũng forward lên parent như trước.
///
/// Với streaming (M17), tiền tố **chỉ được gắn một lần đầu mỗi block** — block bắt
/// đầu khi `reset == true` (mỗi lượt gọi LLM, kèm mỗi lần retry stream). Gắn nhãn
/// vào từng delta khiến UI nối text thành `[subagent r] [subagent r] …`spam mọi
/// token — lỗi thật đã gặp trên production.
struct SubagentIo {
    parent: Arc<dyn RunIo>,
    role: String,
    cancel: CancellationToken,
    /// `true` = delta tiếp theo của block text là delta đầu ⇒ gắn nhãn một lần.
    text_label_pending: AtomicBool,
    /// Như trên cho block reasoning (riêng biệt vì hai luồng delta độc lập nhau).
    reasoning_label_pending: AtomicBool,
}

impl SubagentIo {
    /// Gắn nhãn đúng một lần: nếu delta này mở block (`reset`) thì đặt lại cờ;
    /// delta đầu **không rỗng** của block được bọc nhãn, các delta sau pass-through.
    /// Delta rỗng (marker mở block `("", 0, true)` của `fetch_stream_response`)
    /// KHÔNG tiêu tốn cờ — nếu không, delta nội dung đầu (cũng mang `reset=true`)
    /// sẽ bị gắn nhãn lần nữa.
    fn label_once(pending: &AtomicBool, role: &str, delta: &str, reset: bool) -> String {
        if reset {
            pending.store(true, Ordering::Relaxed);
        }
        if delta.is_empty() {
            return delta.to_string();
        }
        if pending.swap(false, Ordering::Relaxed) {
            format!("[subagent {role}] {delta}")
        } else {
            delta.to_string()
        }
    }
}

#[async_trait]
impl RunIo for SubagentIo {
    fn on_text(&self, text: &str) {
        self.parent
            .on_text(&format!("[subagent {}] {}", self.role, text));
    }

    fn on_text_delta(&self, delta: &str, index: u32, reset: bool) {
        let prefixed = Self::label_once(&self.text_label_pending, &self.role, delta, reset);
        self.parent.on_text_delta(&prefixed, index, reset);
    }

    fn on_reasoning_delta(&self, delta: &str, index: u32, reset: bool) {
        let prefixed = Self::label_once(&self.reasoning_label_pending, &self.role, delta, reset);
        self.parent.on_reasoning_delta(&prefixed, index, reset);
    }

    fn on_tool_start(&self, id: &str, tool: &str, risk: Risk, summary: &str, args: &str) {
        self.parent.on_tool_start(
            id,
            &format!("[subagent {}] {}", self.role, tool),
            risk,
            summary,
            args,
        );
    }

    fn on_tool_end(&self, id: &str, tool: &str, ok: bool, output: &str) {
        self.parent.on_tool_end(
            id,
            &format!("[subagent {}] {}", self.role, tool),
            ok,
            output,
        );
    }

    fn on_plan(&self, steps: &[PlanStep]) {
        self.parent.on_plan(steps);
    }

    async fn confirm(&self, mut ask: ConfirmAsk<'_>) -> Option<Decision> {
        // Forward lên parent — RouterIo tự sinh confirm_id nên không đụng id; tiền tố
        // giúp người dùng biết agent con nào đang xin duyệt (mục 10: actor ghi audit).
        // Role bị ghi đè bằng role khai báo của agent con (luôn là tên `[[roles]]`
        // hợp lệ — dispatcher đã fail-closed) kể cả khi RBAC tắt: nếu forward theo
        // `run_id` của Manager, HUB gắn nhầm thẻ duyệt về role của cha (S5).
        let prefixed = format!("[subagent {}] {}", self.role, ask.prompt);
        ask.prompt = &prefixed;
        ask.role = Some(&self.role);
        self.parent.confirm(ask).await
    }

    fn decision_actor(&self) -> Option<String> {
        self.parent.decision_actor()
    }

    // Scheduler background: giữ nguyên hành vi auto-deny của run nền (mục 14) —
    // forward, không hardcode `false`.
    fn is_background(&self) -> bool {
        self.parent.is_background()
    }

    fn background_tool_allowed(&self, tool: &str) -> bool {
        self.parent.background_tool_allowed(tool)
    }

    fn on_subagent_start(&self, role: &str) {
        self.parent.on_subagent_start(role);
    }

    fn on_subagent_end(&self, role: &str) {
        self.parent.on_subagent_end(role);
    }

    fn cancel_token(&self) -> &CancellationToken {
        &self.cancel
    }
}

/// Gỡ đếm agent con khi ra khỏi phạm vi — kể cả khi future bị drop giữa chừng
/// (timeout `spawn_agent`, huỷ Manager): `Drop` chạy đồng bộ nên không cần `.await`.
struct SubagentActiveGuard {
    io: Arc<dyn RunIo>,
    role: String,
}

impl Drop for SubagentActiveGuard {
    fn drop(&mut self) {
        self.io.on_subagent_end(&self.role);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarize_cắt_và_làm_phẳng_xuống_dòng() {
        let task = "việc cần làm\nnhiều dòng\n";
        assert_eq!(summarize(task), "việc cần làm nhiều dòng");
    }

    #[test]
    fn summarize_cắt_đúng_ranh_giới_ký_tự_unicode() {
        // Tiếng Việt có ký tự nhiều byte — cắt phải không panic.
        let task = "é".repeat(100);
        let title = summarize(&task);
        assert!(title.chars().count() <= TITLE_TASK_CHARS + 1);
        assert!(title.ends_with('…'));
    }

    /// Nhãn `[subagent {role}]` chỉ được gắn MỘT lần đầu mỗi block delta — không
    /// phải vào từng delta (spam streaming, lỗi thật trên production).
    #[test]
    fn label_once_đầu_mỗi_block_chứ_không_từng_delta() {
        let pending = AtomicBool::new(true);
        // Marker mở block rỗng: không gắn nhãn, không tiêu tốn cờ.
        assert_eq!(SubagentIo::label_once(&pending, "designer", "", true), "");
        // Delta nội dung đầu (cũng mang reset=true sau marker): gắn nhãn đúng 1 lần.
        assert_eq!(
            SubagentIo::label_once(&pending, "designer", "Tôi ", true),
            "[subagent designer] Tôi "
        );
        // Các delta sau: nguyên vẹn, không nhãn.
        assert_eq!(
            SubagentIo::label_once(&pending, "designer", "đã nắm skill", false),
            "đã nắm skill"
        );
        assert_eq!(
            SubagentIo::label_once(&pending, "designer", ".", false),
            "."
        );
        // Lượt gọi LLM mới (reset=true) ⇒ block mới ⇒ nhãn lại gắn một lần.
        assert_eq!(SubagentIo::label_once(&pending, "designer", "", true), "");
        assert_eq!(
            SubagentIo::label_once(&pending, "designer", "Tiếp tục", true),
            "[subagent designer] Tiếp tục"
        );
    }

    /// Delta đầu KHÔNG mang reset (trường hợp hiếm: không có marker mở block)
    /// vẫn phải được gắn nhãn — cờ khởi tạo là `true`.
    #[test]
    fn label_once_gắn_nhãn_delta_đầu_tiên_không_cần_reset() {
        let pending = AtomicBool::new(true);
        assert_eq!(
            SubagentIo::label_once(&pending, "qa", "khảo sát", false),
            "[subagent qa] khảo sát"
        );
        assert_eq!(
            SubagentIo::label_once(&pending, "qa", "xong", false),
            "xong"
        );
    }
}
