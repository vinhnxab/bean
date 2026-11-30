//! Test vòng lặp agent (M3) — mọi tình huống chạy với provider dựng sẵn, không mạng,
//! không tốn tiền (agents.md mục 20).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use bean_core::agent::AgentError;
use bean_core::run_io::{Decision, RunIo};
use bean_core::store::MemoryStore;
use bean_core::{RunTurnArgs, run_turn};
use bean_llm::{ChatRequest, LlmError, LlmProvider};
use bean_memory::traits::*;
use bean_security::CapWorkspace;
use bean_security::audit::AuditLog;
use bean_tools::{Tool, ToolCtx, ToolError, ToolRegistry};
use bean_types::{
    Config, LlmDelta, LlmResponse, LlmToolCallDelta, Risk, Role, RolePermissions, SessionId,
    StopReason, ToolCall, ToolSpec, Usage,
};
use tokio_util::sync::CancellationToken;

/// Provider dựng sẵn: trả lần lượt danh sách response; hết thì lỗi (không panic).
struct ScriptProvider {
    responses: Vec<LlmResponse>,
    cursor: AtomicUsize,
}

#[async_trait]
impl LlmProvider for ScriptProvider {
    async fn chat(&self, _req: ChatRequest<'_>) -> Result<LlmResponse, LlmError> {
        let i = self.cursor.fetch_add(1, Ordering::SeqCst);
        self.responses
            .get(i)
            .cloned()
            .ok_or_else(|| LlmError::FakeScript(format!("hết kịch bản tại lượt {i}")))
    }

    async fn chat_stream(&self, _req: ChatRequest<'_>) -> Result<bean_llm::LlmStream, LlmError> {
        use bean_types::LlmDelta;
        use futures_util::stream;

        let i = self.cursor.fetch_add(1, Ordering::SeqCst);
        let response = self
            .responses
            .get(i)
            .cloned()
            .ok_or_else(|| LlmError::FakeScript(format!("hết kịch bản tại lượt {i}")))?;
        let deltas = response
            .text
            .filter(|text| !text.is_empty())
            .map(|text| vec![LlmDelta::Text { text }])
            .unwrap_or_default();
        let finish = vec![
            LlmDelta::Usage {
                usage: response.usage,
            },
            LlmDelta::Stop {
                reason: response.stop,
            },
        ];
        let calls = response
            .tool_calls
            .into_iter()
            .enumerate()
            .map(|(index, call)| {
                LlmDelta::ToolCall(bean_types::LlmToolCallDelta {
                    index,
                    id: Some(call.id),
                    name: Some(call.name),
                    arguments_delta: Some(call.args.to_string()),
                })
            });
        let items: Vec<Result<LlmDelta, LlmError>> =
            calls.chain(deltas).chain(finish).map(Ok).collect();
        Ok(Box::pin(stream::iter(items)))
    }

    fn name(&self) -> &'static str {
        "script"
    }
}

impl std::fmt::Debug for ScriptProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ScriptProvider")
    }
}

/// Tool giả lập: đếm số lần gọi, cấu hình được mức rủi ro, ép lỗi và mô phỏng công việc dài.
struct ProbeTool {
    risk: Risk,
    fail: bool,
    /// Nếu đặt (> 0): tool "làm việc" rất lâu và run bị huỷ sau N ms — dùng để test huỷ.
    cancel_after_ms: AtomicU64,
    calls: AtomicUsize,
}

impl ProbeTool {
    /// Số lần tool đã được gọi.
    fn count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// Lên lịch huỷ run sau `ms` milliseconds kể từ khi tool bắt đầu chạy.
    fn set_cancel_after(&self, ms: u64) {
        self.cancel_after_ms.store(ms, Ordering::Relaxed);
    }
}

#[async_trait]
impl Tool for ProbeTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "probe",
            "tool dùng cho test",
            serde_json::json!({"type": "object"}),
        )
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        self.risk
    }

    async fn call(&self, ctx: &ToolCtx, _args: serde_json::Value) -> Result<String, ToolError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let scheduled = self.cancel_after_ms.load(Ordering::Relaxed);
        if scheduled > 0 {
            // Mô phỏng công việc dài: hẹn huỷ run rồi "làm việc" 30 giây (sẽ bị cắt bởi
            // vòng lặp khi token bị huỷ — không bao giờ chờ hết 30 giây này trong test).
            let token = ctx.cancel.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(scheduled)).await;
                token.cancel();
            });
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
        if self.fail {
            Err(ToolError::Io("lỗi có chủ đích cho test".into()))
        } else {
            Ok("ok-probe".into())
        }
    }
}

impl std::fmt::Debug for ProbeTool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ProbeTool")
    }
}

/// `RunIo` ghi event vào buffer; `confirm` trả quyết định đặt sẵn (mặc định: không phản hồi).
/// Kèm bộ đếm cho test policy M4: số lần `confirm` được gọi + `allow_in_session` từng lần.
struct TestIo {
    cancel: CancellationToken,
    decision: Option<Decision>,
    events: Arc<Mutex<Vec<String>>>,
    confirm_count: Arc<AtomicUsize>,
    allow_in_session_flags: Arc<Mutex<Vec<bool>>>,
    /// Prompt đầy đủ từng lần `confirm` (D27: assert diff trong thẻ xác nhận).
    prompts: Arc<Mutex<Vec<String>>>,
    /// Kế hoạch bước mà agent loop đã phát (D25) — mỗi lần `on_plan` một phần tử.
    plans: Arc<Mutex<Vec<Vec<bean_types::PlanStep>>>>,
}

impl Clone for TestIo {
    fn clone(&self) -> Self {
        Self {
            cancel: self.cancel.clone(),
            decision: self.decision,
            events: self.events.clone(),
            confirm_count: self.confirm_count.clone(),
            allow_in_session_flags: self.allow_in_session_flags.clone(),
            prompts: self.prompts.clone(),
            plans: self.plans.clone(),
        }
    }
}

impl TestIo {
    fn new(decision: Option<Decision>) -> Self {
        Self {
            cancel: CancellationToken::new(),
            decision,
            events: Arc::new(Mutex::new(Vec::new())),
            confirm_count: Arc::new(AtomicUsize::new(0)),
            allow_in_session_flags: Arc::new(Mutex::new(Vec::new())),
            prompts: Arc::new(Mutex::new(Vec::new())),
            plans: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Io cho phép mọi confirm (quyết định ALLOW cho mọi mức rủi ro).
    fn allow_all() -> Self {
        Self::new(Some(Decision::Allow))
    }

    fn events(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }

    /// Tất cả kế hoạch bước agent loop đã phát (D25) — mỗi lần `on_plan` một phần tử.
    fn plans(&self) -> Vec<Vec<bean_types::PlanStep>> {
        self.plans.lock().unwrap().clone()
    }

    /// Prompt đầy đủ của từng lần xác nhận (mục 12.1.4 + D27).
    fn prompts(&self) -> Vec<String> {
        self.prompts.lock().unwrap().clone()
    }
}

#[async_trait]
impl RunIo for TestIo {
    fn on_text(&self, text: &str) {
        self.events.lock().unwrap().push(format!("text:{text}"));
    }

    fn on_tool_start(&self, _id: &str, tool: &str, _risk: Risk, summary: &str, args: &str) {
        self.events
            .lock()
            .unwrap()
            .push(format!("start:{tool}:{summary}:{args}"));
    }

    fn on_tool_end(&self, _id: &str, tool: &str, ok: bool, output: &str) {
        self.events
            .lock()
            .unwrap()
            .push(format!("end:{tool}:{ok}:{output}"));
    }

    fn on_plan(&self, steps: &[bean_types::PlanStep]) {
        self.plans.lock().unwrap().push(steps.to_vec());
    }

    async fn confirm(
        &self,
        _id: &str,
        _tool: &str,
        _risk: Risk,
        _prompt: &str,
        allow_in_session: bool,
        _timeout: Duration,
    ) -> Option<Decision> {
        self.confirm_count.fetch_add(1, Ordering::SeqCst);
        self.allow_in_session_flags
            .lock()
            .unwrap()
            .push(allow_in_session);
        self.prompts.lock().unwrap().push(_prompt.to_string());
        self.decision
    }

    fn cancel_token(&self) -> &CancellationToken {
        &self.cancel
    }
}

fn cfg(max_steps: u32) -> Config {
    let mut c = Config::default();
    c.agent.max_steps = max_steps;
    c.security.tool_timeout_seconds = 5;
    c
}

fn text_resp(t: &str) -> LlmResponse {
    LlmResponse::text_only(t)
}

fn tool_resp(calls: Vec<ToolCall>) -> LlmResponse {
    LlmResponse::with_tool_calls(calls)
}

fn probe_call(id: &str) -> ToolCall {
    ToolCall::new(id, "probe", serde_json::json!({}))
}

fn named_call(id: &str, name: &str) -> ToolCall {
    ToolCall::new(id, name, serde_json::json!({}))
}

/// Tool đo song song (lộ trình mục 5a): đếm số call đang chạy đồng thời qua
/// `active`/`max_active` — chạy thật tuần tự thì `max_active` luôn là 1.
struct ConcurrencyTool {
    name: &'static str,
    risk: Risk,
    delay: Duration,
    active: AtomicUsize,
    max_active: AtomicUsize,
    calls: AtomicUsize,
}

impl ConcurrencyTool {
    fn safe(name: &'static str, delay: Duration) -> Arc<Self> {
        Arc::new(Self {
            name,
            risk: Risk::Safe,
            delay,
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
        })
    }

    fn confirm(name: &'static str) -> Arc<Self> {
        Arc::new(Self {
            name,
            risk: Risk::Confirm,
            delay: Duration::ZERO,
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
        })
    }

    fn max_active(&self) -> usize {
        self.max_active.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Tool for ConcurrencyTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            self.name,
            "tool đo song song cho test",
            serde_json::json!({"type": "object"}),
        )
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        self.risk
    }

    async fn call(&self, _ctx: &ToolCtx, _args: serde_json::Value) -> Result<String, ToolError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_active.fetch_max(now, Ordering::SeqCst);
        tokio::time::sleep(self.delay).await;
        self.active.fetch_sub(1, Ordering::SeqCst);
        Ok("ok-parallel".into())
    }
}

impl std::fmt::Debug for ConcurrencyTool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ConcurrencyTool")
    }
}

/// Registry nhiều tool + workspace tạm (bản đa-tool của `registry_with`).
fn registry_with_tools(tools: Vec<Arc<dyn Tool>>) -> (tempfile::TempDir, ToolRegistry) {
    let dir = tempfile::tempdir().unwrap();
    let ws = Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap());
    let mut reg = ToolRegistry::with_workspace(ws);
    for tool in tools {
        reg.register(tool).unwrap();
    }
    (dir, reg)
}

/// Registry + workspace tạm. Trả về `TempDir` để test giữ thư mục sống đủ lâu
/// (khi `TempDir` bị drop, thư mục tạm bị xoá).
fn registry_with(tool: Arc<dyn Tool>) -> (tempfile::TempDir, ToolRegistry) {
    let dir = tempfile::tempdir().unwrap();
    let ws = Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap());
    let mut reg = ToolRegistry::with_workspace(ws);
    reg.register(tool).unwrap();
    (dir, reg)
}

fn probe(risk: Risk, fail: bool) -> (Arc<ProbeTool>, tempfile::TempDir, ToolRegistry) {
    let t = Arc::new(ProbeTool {
        risk,
        fail,
        cancel_after_ms: AtomicU64::new(0),
        calls: AtomicUsize::new(0),
    });
    let (ws, reg) = registry_with(t.clone());
    (t, ws, reg)
}

async fn turn(
    responses: Vec<LlmResponse>,
    registry: &ToolRegistry,
    io: &TestIo,
    store: &MemoryStore,
    cfg: &Config,
) -> Result<String, AgentError> {
    let provider = ScriptProvider {
        responses,
        cursor: AtomicUsize::new(0),
    };
    let owned_io = Arc::new(io.clone());
    let perms = RolePermissions::unrestricted("test");

    run_turn(RunTurnArgs {
        subagents: None,
        store,
        registry,
        llm: &provider,
        config: cfg,
        session: SessionId::new(1),
        user_image: None,
        user_text: "bắt đầu".into(),
        io: owned_io.clone(),
        cancel: owned_io.cancel.clone(),
        // (M4) Test mặc định: không persist allow-in-session giữa các call trong test
        // khác — test policy riêng truyền Some(...) qua `turn_sec`.
        session_policy: None,
        audit: None,
        channel: "cli",
        skills_index: "",
        permissions: &perms,
        project: "default",
        alerts: None,

        checkpoints: None,
    })
    .await
}

async fn tool_messages(store: &MemoryStore) -> Vec<bean_types::Message> {
    store
        .history(SessionId::new(1), None, 0)
        .await
        .unwrap()
        .into_iter()
        .filter(|m| m.role == bean_types::Role::Tool)
        .collect()
}

/// 1. Kết thúc đúng: model trả text, không gọi tool.
#[tokio::test]
async fn finishes_when_model_answers_without_tools() {
    let (_, _ws, reg) = probe(Risk::Safe, false);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let out = turn(vec![text_resp("Xong rồi nhé")], &reg, &io, &store, &cfg(5))
        .await
        .unwrap();
    assert_eq!(out, "Xong rồi nhé");
    let hist = store.history(SessionId::new(1), None, 0).await.unwrap();
    assert_eq!(hist.len(), 2); // user + assistant
    assert!(tool_messages(&store).await.is_empty());
}

/// Hồi quy: provider kết thúc lượt mà trả về **không có chữ nào** thì Bean phải nói rõ
/// lý do, không được trả tin nhắn rỗng.
///
/// Đo thật trên OpenRouter: `nvidia/nemotron-3-super-120b-a12b:free` là model reasoning;
/// với `max_tokens` nhỏ nó dùng hết ngân sách cho `reasoning` rồi trả `content: null`
/// + `finish_reason: length`. Trước đây `unwrap_or_default()` biến thành chuỗi rỗng và UI
/// hiện một dòng assistant trống — người dùng không hề biết vì sao.
#[tokio::test]
async fn empty_final_response_is_explained_not_silent() {
    let (_, _ws, reg) = probe(Risk::Safe, false);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let truncated = LlmResponse {
        text: None,
        tool_calls: Vec::new(),
        stop: StopReason::MaxTokens,
        usage: Usage::default(),
    };

    let out = turn(vec![truncated], &reg, &io, &store, &cfg(5))
        .await
        .unwrap();

    assert!(!out.trim().is_empty(), "không được trả tin nhắn rỗng");
    assert!(
        out.contains("max_tokens"),
        "phải chỉ ra nguyên nhân và cách sửa: {out}"
    );

    // Lịch sử không được lưu message assistant rỗng.
    let hist = store.history(SessionId::new(1), None, 0).await.unwrap();
    assert!(
        hist.iter()
            .all(|m| m.text.as_deref().unwrap_or("").trim() != ""),
        "không được ghi message rỗng vào DB: {hist:?}"
    );
}

/// Cùng tình huống nhưng **không** phải hết token: vẫn phải có thông báo, chỉ không
/// quy chụp nguyên nhân "hết token" khi không đúng.
#[tokio::test]
async fn empty_final_response_without_max_tokens_stays_generic() {
    let (_, _ws, reg) = probe(Risk::Safe, false);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let silent = LlmResponse {
        text: Some("   \n ".into()),
        tool_calls: Vec::new(),
        stop: StopReason::EndTurn,
        usage: Usage::default(),
    };

    let out = turn(vec![silent], &reg, &io, &store, &cfg(5))
        .await
        .unwrap();

    assert!(
        !out.trim().is_empty(),
        "khoảng trắng cũng phải bị coi là rỗng"
    );
    assert!(
        !out.contains("max_tokens"),
        "không được đoán sai thành hết token: {out}"
    );
}

/// 2. Chạy tool rồi trả lời cuối; tool result không lỗi được ghi đủ.
#[tokio::test]
async fn runs_tool_then_final_answer() {
    let (t, _ws, reg) = probe(Risk::Safe, false);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let out = turn(
        vec![tool_resp(vec![probe_call("c1")]), text_resp("xong")],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();
    assert_eq!(t.count(), 1);
    assert_eq!(out, "xong");
    let msgs = tool_messages(&store).await;
    assert_eq!(msgs.len(), 1);
    assert!(!msgs[0].is_error);
    assert_eq!(msgs[0].tool_call_id.as_deref(), Some("c1"));
    // Event tool_start/tool_end đã phát cho UI.
    let events = io.events();
    assert!(events.iter().any(|e| e.starts_with("start:probe:")));
    assert!(events.iter().any(|e| e.starts_with("end:probe:true:")));
}

#[tokio::test]
async fn streaming_deltas_are_emitted_and_assembled_into_tool_call() {
    struct StreamProvider {
        calls: AtomicUsize,
    }
    impl std::fmt::Debug for StreamProvider {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("StreamProvider")
                .field("calls", &self.calls)
                .finish()
        }
    }
    #[async_trait]
    impl LlmProvider for StreamProvider {
        async fn chat(&self, _request: ChatRequest<'_>) -> Result<LlmResponse, LlmError> {
            Ok(LlmResponse::text_only("không dùng"))
        }
        async fn chat_stream_with_model(
            &self,
            _request: ChatRequest<'_>,
            _model: &str,
        ) -> Result<bean_llm::LlmStream, LlmError> {
            use futures_util::stream;
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                let first = vec![
                    Ok(LlmDelta::Text {
                        text: "đang kiểm tra".into(),
                    }),
                    Ok(LlmDelta::ToolCall(LlmToolCallDelta {
                        index: 0,
                        id: Some("c-stream".into()),
                        name: Some("probe".into()),
                        arguments_delta: Some("{\"x\":".into()),
                    })),
                    Ok(LlmDelta::ToolCall(LlmToolCallDelta {
                        index: 0,
                        id: None,
                        name: None,
                        arguments_delta: Some("1}".into()),
                    })),
                    Ok(LlmDelta::Stop {
                        reason: StopReason::ToolUse,
                    }),
                ];
                return Ok(Box::pin(stream::iter(first)));
            }
            let second = vec![
                Ok(LlmDelta::Text {
                    text: "xong".into(),
                }),
                Ok(LlmDelta::Stop {
                    reason: StopReason::EndTurn,
                }),
            ];
            Ok(Box::pin(stream::iter(second)))
        }
        fn name(&self) -> &'static str {
            "stream"
        }
    }

    let (probe, _ws, reg) = probe(Risk::Safe, false);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let provider = StreamProvider {
        calls: AtomicUsize::new(0),
    };
    let perms = RolePermissions::unrestricted("test");

    let out = run_turn(RunTurnArgs {
        subagents: None,
        store: &store,
        registry: &reg,
        llm: &provider,
        config: &cfg(5),
        session: SessionId::new(1),
        user_image: None,
        user_text: "stream".into(),
        io: Arc::new(io.clone()),
        cancel: io.cancel.clone(),
        session_policy: None,
        audit: None,
        channel: "cli",
        skills_index: "",
        permissions: &perms,
        project: "default",
        alerts: None,

        checkpoints: None,
    })
    .await
    .unwrap();
    assert_eq!(out, "xong");
    assert_eq!(probe.count(), 1);
    let history = store.history(SessionId::new(1), None, 0).await.unwrap();
    let assistant_with_tool = history
        .iter()
        .find(|message| !message.tool_calls.is_empty())
        .unwrap();
    assert_eq!(assistant_with_tool.text.as_deref(), Some("đang kiểm tra"));
    assert_eq!(
        assistant_with_tool.tool_calls[0].args,
        serde_json::json!({"x": 1})
    );
}

/// 3. Dừng ở `max_steps`: mỗi bước đều phát tool call thì dừng đúng số bước.
#[tokio::test]
async fn stops_at_max_steps() {
    let (t, _ws, reg) = probe(Risk::Safe, false);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let responses: Vec<LlmResponse> = (0..3)
        .map(|i| tool_resp(vec![probe_call(&format!("c{i}"))]))
        .collect();
    let out = turn(responses, &reg, &io, &store, &cfg(3)).await.unwrap();
    assert_eq!(t.count(), 3);
    assert!(out.contains("giới hạn số bước"), "{out}");
    let history = store.history(SessionId::new(1), None, 0).await.unwrap();
    assert_eq!(
        history.last().and_then(|m| m.text.as_deref()),
        Some(out.as_str())
    );
}

#[tokio::test]
async fn stops_with_persisted_notice_when_daily_budget_is_exceeded() {
    let (_ws, reg) = registry_with(Arc::new(ProbeTool {
        risk: Risk::Safe,
        fail: false,
        cancel_after_ms: AtomicU64::new(0),
        calls: AtomicUsize::new(0),
    }));
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let mut config = cfg(5);
    config.security.daily_token_budget = 10;
    let mut response = text_resp("provider đã trả lời");
    response.usage = Usage {
        input_tokens: 6,
        output_tokens: 5,
    };
    let out = turn(vec![response], &reg, &io, &store, &config)
        .await
        .unwrap();
    assert!(out.contains("ngân sách token/ngày"), "{out}");
    let history = store.history(SessionId::new(1), None, 0).await.unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(
        history.last().and_then(|m| m.text.as_deref()),
        Some(out.as_str())
    );
}

fn files_registry() -> (tempfile::TempDir, ToolRegistry) {
    let dir = tempfile::tempdir().unwrap();
    let ws = Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap());
    let mut reg = ToolRegistry::with_workspace(ws);
    for t in bean_tools::builtin::file_tools() {
        reg.register(t).unwrap();
    }
    (dir, reg)
}

/// 4. Tool lỗi (file không tồn tại) không làm crash — thành tool result `is_error`.
#[tokio::test]
async fn tool_error_becomes_is_error_result() {
    let (_ws, reg) = files_registry();
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let call = ToolCall::new("c1", "read_file", serde_json::json!({"path": "thiếu.txt"}));
    let out = turn(
        vec![tool_resp(vec![call]), text_resp("đã xử lý")],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();
    assert_eq!(out, "đã xử lý");
    let msgs = tool_messages(&store).await;
    assert_eq!(msgs.len(), 1);
    assert!(msgs[0].is_error);
    assert!(
        msgs[0]
            .text
            .as_deref()
            .unwrap_or_default()
            .contains("thiếu.txt")
    );
}

/// 5. Tool không tồn tại → lỗi rõ ràng, không crash.
#[tokio::test]
async fn unknown_tool_returns_clear_error() {
    let (_, _ws, reg) = probe(Risk::Safe, false);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let call = ToolCall::new("c1", "tool_lạ", serde_json::json!({}));
    turn(
        vec![tool_resp(vec![call]), text_resp("ok")],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();
    let msgs = tool_messages(&store).await;
    assert!(msgs[0].is_error);
    assert!(
        msgs[0]
            .text
            .as_deref()
            .unwrap_or_default()
            .contains("tool_lạ")
    );
}

/// 6. Tham số sai kiểu và tham số thừa đều bị từ chối (`deny_unknown_fields`).
#[tokio::test]
async fn wrong_and_unknown_args_rejected() {
    let (_ws, reg) = files_registry();
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let calls = vec![
        ToolCall::new("c1", "read_file", serde_json::json!({"path": 123})), // sai kiểu
        ToolCall::new(
            "c2",
            "read_file",
            serde_json::json!({"path": "a", "evil": true}),
        ), // thừa
    ];
    turn(
        vec![tool_resp(calls), text_resp("ok")],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();
    let msgs = tool_messages(&store).await;
    assert_eq!(msgs.len(), 2);
    assert!(msgs.iter().all(|m| m.is_error));
    assert!(msgs.iter().any(|m| m.tool_call_id.as_deref() == Some("c1")));
    assert!(msgs.iter().any(|m| m.tool_call_id.as_deref() == Some("c2")));
}

/// 7. Cắt output > 20.000 ký tự: không panic với tiếng Việt/emoji, cắt đúng ranh giới.
#[tokio::test]
async fn truncate_output_utf8_safe_viet_emoji() {
    // Tool trả chuỗi dài gồm emoji 4 byte xen tiếng Việt.
    struct Big {
        body: String,
    }
    #[async_trait]
    impl Tool for Big {
        fn spec(&self) -> ToolSpec {
            ToolSpec::new(
                "big",
                "trả chuỗi dài",
                serde_json::json!({"type": "object"}),
            )
        }
        fn risk(&self, _a: &serde_json::Value) -> Risk {
            Risk::Safe
        }
        async fn call(
            &self,
            _ctx: &ToolCtx,
            _args: serde_json::Value,
        ) -> Result<String, ToolError> {
            Ok(self.body.clone())
        }
    }
    impl std::fmt::Debug for Big {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Big")
        }
    }
    let (_ws, reg) = registry_with(Arc::new(Big {
        body: "hả🧸ệ".repeat(6000),
    })); // 24_000 ký tự
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    turn(
        vec![
            tool_resp(vec![ToolCall::new("c1", "big", serde_json::json!({}))]),
            text_resp("ok"),
        ],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();
    let msgs = tool_messages(&store).await;
    let text = msgs[0].text.clone().unwrap_or_default();
    assert!(text.contains("đã cắt"), "{text}");
    // 20_000 ký tự thân + phần ghi chú.
    assert!(text.chars().count() <= 20_100);
    assert!(text.chars().count() >= 20_000);
    // Không có replacement char (điểm cắt lệch byte).
    assert!(!text.contains('\u{FFFD}'));
}

/// 8. Chống lặp: 2 lần thất bại giống nhau → gợi ý trong result; lần 3 chặn và dừng run.
#[tokio::test]
async fn repeat_failure_hint_then_stop_on_third() {
    let (t, _ws, reg) = probe(Risk::Safe, true); // tool luôn lỗi
    let io = TestIo::allow_all();
    let store = MemoryStore::new();
    let responses: Vec<LlmResponse> = (0..3)
        .map(|i| tool_resp(vec![probe_call(&format!("c{i}"))]))
        .collect();
    let out = turn(responses, &reg, &io, &store, &cfg(10)).await;
    // Run kết thúc bằng lỗi chống lặp.
    assert!(matches!(out, Err(AgentError::RepeatFailure(_))), "{out:?}");
    // Chỉ gọi 2 lần: lần 3 bị chặn trước khi thực thi.
    assert_eq!(t.count(), 2);
    // Tool result cuối mang gợi ý "thử cách khác".
    let msgs = tool_messages(&store).await;
    let last = msgs.last().unwrap();
    assert!(last.is_error);
    assert!(
        last.text
            .as_deref()
            .unwrap_or_default()
            .contains("thử cách khác")
    );
}

/// 9. Confirm — cho phép: tool chạy, result không lỗi.
#[tokio::test]
async fn confirm_allowed_runs_tool() {
    let (t, _ws, reg) = probe(Risk::Confirm, false);
    let io = TestIo::allow_all();
    let store = MemoryStore::new();
    turn(
        vec![tool_resp(vec![probe_call("c1")]), text_resp("ok")],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();
    assert_eq!(t.count(), 1);
    let msgs = tool_messages(&store).await;
    assert!(!msgs[0].is_error);
    assert_eq!(msgs[0].text.as_deref(), Some("ok-probe"));
}

/// 10. Confirm — từ chối: tool không chạy, result lỗi "từ chối".
#[tokio::test]
async fn confirm_denied_yields_error_result() {
    let (t, _ws, reg) = probe(Risk::Confirm, false);
    let io = TestIo::new(Some(Decision::Deny));
    let store = MemoryStore::new();
    turn(
        vec![tool_resp(vec![probe_call("c1")]), text_resp("ok")],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();
    assert_eq!(t.count(), 0);
    let msgs = tool_messages(&store).await;
    assert!(msgs[0].is_error);
    assert!(
        msgs[0]
            .text
            .as_deref()
            .unwrap_or_default()
            .contains("từ chối")
    );
}

/// 11. Huỷ giữa chừng: vẫn ghi tool result "[bị người dùng huỷ]" để lịch sử giữ cặp hợp lệ.
#[tokio::test]
async fn cancellation_persists_placeholder_results() {
    let (t, _ws, reg) = probe(Risk::Safe, false);
    // Huỷ 50 ms sau khi tool bắt đầu; tool "làm việc" 30 s nên chắc chắn bị cắt giữa chừng.
    t.set_cancel_after(50);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let res = turn(
        vec![tool_resp(vec![probe_call("c1")])],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await;
    assert!(res.is_err(), "run phải kết thúc khi bị huỷ: {res:?}");
    let msgs = tool_messages(&store).await;
    assert_eq!(msgs.len(), 1);
    assert!(msgs[0].is_error);
    assert!(
        msgs[0]
            .text
            .as_deref()
            .unwrap_or_default()
            .contains("bị người dùng huỷ")
    );
}

// ---------------------------------------------------------------------------
// M5/D8.10 — system prompt gửi đúng một lần
// ---------------------------------------------------------------------------

/// Một lượt gọi LLM đã ghi lại để kiểm tra system prompt.
#[derive(Debug)]
struct RecordedRequest {
    system: String,
    roles: Vec<Role>,
    first_text: Option<String>,
    /// System prompt có bị lặp thành message nào không.
    system_leaked_into_messages: bool,
}

/// Provider ghi lại request rồi trả về text tĩnh (nên mỗi lượt chỉ chạy một vòng).
#[derive(Debug)]
struct RecordingProvider {
    seen: Mutex<Vec<RecordedRequest>>,
}

#[async_trait]
impl LlmProvider for RecordingProvider {
    async fn chat(&self, req: ChatRequest<'_>) -> Result<LlmResponse, LlmError> {
        self.seen.lock().unwrap().push(RecordedRequest {
            system: req.system.to_string(),
            roles: req.messages.iter().map(|message| message.role).collect(),
            first_text: req
                .messages
                .first()
                .and_then(|message| message.text.clone()),
            system_leaked_into_messages: req.messages.iter().any(|message| {
                message
                    .text
                    .as_deref()
                    .is_some_and(|text| text.starts_with("You are "))
            }),
        });
        Ok(LlmResponse::text_only("xong"))
    }

    fn name(&self) -> &'static str {
        "recording"
    }
}

/// System prompt phải nằm ở `ChatRequest.system` và **không** bị nhân bản thành message
/// `User` (M3 từng làm vậy — tốn token gấp đôi). Message đầu tiên phải là tin người dùng
/// thật, đúng mục 8.2.
#[tokio::test]
async fn system_prompt_is_sent_once_via_system_field() {
    let (_probe, _ws, reg) = probe(Risk::Safe, false);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let provider = RecordingProvider {
        seen: Mutex::new(Vec::new()),
    };

    let owned_io = Arc::new(io);
    let perms = RolePermissions::unrestricted("test");

    let out = run_turn(RunTurnArgs {
        subagents: None,
        store: &store,
        registry: &reg,
        llm: &provider,
        config: &cfg(5),
        session: SessionId::new(1),
        user_image: None,
        user_text: "xin chào".into(),
        io: owned_io.clone(),
        cancel: owned_io.cancel.clone(),
        session_policy: None,
        audit: None,
        channel: "cli",
        skills_index: "",
        permissions: &perms,
        project: "default",
        alerts: None,

        checkpoints: None,
    })
    .await
    .unwrap();
    assert_eq!(out, "xong");

    let seen = provider.seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "trả lời ngay ⇒ chỉ một lượt gọi LLM");
    let first = seen.first().unwrap();
    assert!(
        first.system.contains("You are"),
        "system prompt phải nằm ở ChatRequest.system"
    );
    assert!(
        !first.system_leaked_into_messages,
        "system prompt bị nhân bản thành message"
    );
    assert_eq!(first.roles.first().copied(), Some(Role::User));
    assert_eq!(first.first_text.as_deref(), Some("xin chào"));
}

/// (Lộ trình mục 5a) Hai tool `Safe` liên tiếp trong cùng lượt model chạy **song song**:
/// đo bằng số call đồng thời tối đa, và mọi result đều được ghi đủ cặp.
#[tokio::test]
async fn parallel_safe_tools_run_concurrently() {
    let safe = ConcurrencyTool::safe("probe", Duration::from_millis(150));
    let (_ws, reg) = registry_with_tools(vec![safe.clone() as Arc<dyn Tool>]);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let out = turn(
        vec![
            tool_resp(vec![probe_call("p1"), probe_call("p2")]),
            text_resp("xong"),
        ],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();
    assert_eq!(out, "xong");
    assert_eq!(safe.calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        safe.max_active(),
        2,
        "hai tool Safe liên tiếp phải chạy đồng thời"
    );
    let results = tool_messages(&store).await;
    assert_eq!(results.len(), 2, "mọi tool call phải có result");
    let ids: Vec<String> = results
        .iter()
        .filter_map(|m| m.tool_call_id.clone())
        .collect();
    assert!(ids.contains(&"p1".to_string()) && ids.contains(&"p2".to_string()));
}

/// Tắt `agent.parallel_safe_tools` ⇒ hoàn toàn tuần tự như trước (kill-switch).
#[tokio::test]
async fn parallel_safe_tools_disabled_runs_sequentially() {
    let safe = ConcurrencyTool::safe("probe", Duration::from_millis(120));
    let (_ws, reg) = registry_with_tools(vec![safe.clone() as Arc<dyn Tool>]);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    let mut config = cfg(5);
    config.agent.parallel_safe_tools = false;
    turn(
        vec![
            tool_resp(vec![probe_call("p1"), probe_call("p2")]),
            text_resp("xong"),
        ],
        &reg,
        &io,
        &store,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(
        safe.max_active(),
        1,
        "tắt cấu hình ⇒ không bao giờ chạy đồng thời"
    );
}

/// Nhóm song song chỉ gồm tool `Safe` **liên tiếp**: [safe, safe, confirm] chạy
/// hai tool Safe đồng thời rồi tool Confirm tuần tự — chỉ tool Confirm được hỏi,
/// và từ chối vẫn ghi result lỗi đúng cặp.
#[tokio::test]
async fn parallel_group_then_confirm_stays_sequential() {
    let safe = ConcurrencyTool::safe("probe", Duration::from_millis(120));
    let gate = ConcurrencyTool::confirm("gate");
    let (_ws, reg) = registry_with_tools(vec![
        safe.clone() as Arc<dyn Tool>,
        gate.clone() as Arc<dyn Tool>,
    ]);
    // Deny ngay: tool Confirm phải bị chặn mà không chờ timeout.
    let io = TestIo::new(Some(Decision::Deny));
    let store = MemoryStore::new();
    turn(
        vec![
            tool_resp(vec![
                probe_call("p1"),
                probe_call("p2"),
                named_call("g1", "gate"),
            ]),
            text_resp("xong"),
        ],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();
    assert_eq!(
        io.confirm_count.load(Ordering::SeqCst),
        1,
        "chỉ tool Confirm được hỏi xác nhận"
    );
    assert_eq!(
        safe.max_active(),
        2,
        "hai tool Safe vẫn chạy đồng thời trước tool Confirm"
    );
    let results = tool_messages(&store).await;
    assert_eq!(results.len(), 3, "mọi tool call phải có result");
    let denied = results
        .iter()
        .find(|m| m.tool_call_id.as_deref() == Some("g1"))
        .unwrap();
    assert!(denied.is_error, "bị từ chối ⇒ result là lỗi");
}

/// (D25) Model gọi `update_plan` → agent loop phải phát kế hoạch qua `on_plan`
/// **trước khi** tool chạy, và lịch sử vẫn giữ cặp tool_use/tool_result như mọi tool.
#[tokio::test]
async fn update_plan_phat_ke_hoach_qua_run_io() {
    let (_ws, reg) = registry_with(bean_tools::builtin::plan::tool());
    let io = TestIo::allow_all();
    let store = MemoryStore::new();
    let call = ToolCall::new(
        "plan-1",
        bean_tools::builtin::plan::PLAN_TOOL,
        serde_json::json!({
            "steps": [
                { "title": "Đọc bug report", "status": "done" },
                { "title": "Sửa code", "status": "in_progress" },
                { "title": "Chạy test", "status": "pending" }
            ]
        }),
    );

    let _ = turn(
        vec![tool_resp(vec![call]), text_resp("xong")],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();

    let plans = io.plans();
    assert_eq!(
        plans.len(),
        1,
        "phát đúng một lần cho một lần gọi: {plans:?}"
    );
    assert_eq!(plans[0].len(), 3);
    assert_eq!(plans[0][0].status, bean_types::PlanStepStatus::Done);
    assert_eq!(plans[0][1].status, bean_types::PlanStepStatus::InProgress);
    assert_eq!(plans[0][2].title, "Chạy test");

    // Tool vẫn chạy thật để lịch sử có cặp tool_use/tool_result.
    let results = tool_messages(&store).await;
    assert_eq!(results.len(), 1);
    assert!(!results[0].is_error);
    assert!(
        results[0]
            .text
            .as_deref()
            .unwrap_or_default()
            .contains("3 bước"),
        "result phải là bản tóm tắt kế hoạch: {:?}",
        results[0].text
    );
}

/// (D25) Args sai schema → không phát kế hoạch ra UI; tool trả lỗi rõ ràng để model tự sửa.
#[tokio::test]
async fn update_plan_args_sai_khong_phat_su_kien() {
    let (_ws, reg) = registry_with(bean_tools::builtin::plan::tool());
    let io = TestIo::allow_all();
    let store = MemoryStore::new();
    let empty = ToolCall::new(
        "plan-empty",
        bean_tools::builtin::plan::PLAN_TOOL,
        serde_json::json!({ "steps": [] }),
    );
    let malformed = ToolCall::new(
        "plan-bad",
        bean_tools::builtin::plan::PLAN_TOOL,
        serde_json::json!({ "steps": [{ "title": "a", "status": "hoàn tất" }] }),
    );

    let _ = turn(
        vec![tool_resp(vec![empty, malformed]), text_resp("xong")],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();

    assert!(io.plans().is_empty(), "args sai không được phát ra UI");

    let results = tool_messages(&store).await;
    assert_eq!(results.len(), 2);
    for result in results {
        assert!(result.is_error, "steps rỗng/sai phải là result lỗi");
        assert!(
            result.text.as_deref().unwrap_or_default().contains("steps"),
            "lỗi phải nêu tham số hợp lệ để model tự sửa: {:?}",
            result.text
        );
    }
}

/// (D27) Thẻ xác nhận của `write_file` hiển thị **diff thật** thay vì preview
/// `content=<toàn bộ>` — người dùng duyệt nhanh mà vẫn thấy rõ thay đổi.
#[tokio::test]
async fn write_file_confirm_prompt_contains_diff() {
    let (dir, reg) = files_registry();
    std::fs::write(dir.path().join("f.txt"), "dòng cũ\n").unwrap();
    let io = TestIo::new(Some(Decision::Allow));
    let store = MemoryStore::new();
    let call = ToolCall::new(
        "c1",
        "write_file",
        serde_json::json!({"path": "f.txt", "content": "dòng cũ\ndòng mới\n"}),
    );
    turn(
        vec![tool_resp(vec![call]), text_resp("đã ghi")],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();
    let prompts = io.prompts();
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("write_file"), "{}", prompts[0]);
    assert!(
        prompts[0].contains("ghi đè (1 dòng → 2 dòng)"),
        "{}",
        prompts[0]
    );
    assert!(prompts[0].contains("+dòng mới"), "{}", prompts[0]);
    assert!(
        !prompts[0].contains("content="),
        "preview k=v phải bị thay bằng diff: {}",
        prompts[0]
    );
}

/// (D27) `edit_file` với `old` xuất hiện nhiều lần: thẻ cảnh báo trước lỗi
/// thay vì để người dùng duyệt mù một hành động sẽ thất bại.
#[tokio::test]
async fn edit_file_confirm_prompt_warns_non_unique_old() {
    let (dir, reg) = files_registry();
    std::fs::write(dir.path().join("f.txt"), "abc\nabc\n").unwrap();
    let io = TestIo::new(Some(Decision::Allow));
    let store = MemoryStore::new();
    let call = ToolCall::new(
        "c1",
        "edit_file",
        serde_json::json!({"path": "f.txt", "old": "abc", "new": "x"}),
    );
    turn(
        vec![tool_resp(vec![call]), text_resp("xong")],
        &reg,
        &io,
        &store,
        &cfg(5),
    )
    .await
    .unwrap();
    let prompts = io.prompts();
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("xuất hiện 2 lần"), "{}", prompts[0]);
    assert!(
        !prompts[0].contains("--- a/"),
        "không có khối diff khi sẽ lỗi: {}",
        prompts[0]
    );
}

// ===== (Hooks `[[hooks]]`) pre/post tool use — chạy lệnh shell thật qua vòng lặp =====

use bean_types::config::{HookEntry, HookPhase};

fn hook(phase: HookPhase, matcher: &str, command: &str) -> HookEntry {
    HookEntry {
        phase,
        matcher: matcher.to_string(),
        command: command.to_string(),
        timeout_seconds: 5,
    }
}

fn cfg_with_hooks(max_steps: u32, hooks: Vec<HookEntry>) -> Config {
    let mut c = cfg(max_steps);
    c.hooks = hooks;
    c
}

/// Như `turn` nhưng cầm audit log để kiểm chứng entry `hook_pre`/`hook_post`.
async fn turn_audited(
    responses: Vec<LlmResponse>,
    registry: &ToolRegistry,
    io: &TestIo,
    store: &MemoryStore,
    config: &Config,
    audit: &Arc<AuditLog>,
) -> String {
    let provider = ScriptProvider {
        responses,
        cursor: AtomicUsize::new(0),
    };
    let owned_io = Arc::new(io.clone());
    let perms = RolePermissions::unrestricted("test");

    run_turn(RunTurnArgs {
        subagents: None,
        store,
        registry,
        llm: &provider,
        config,
        session: SessionId::new(1),
        user_image: None,
        user_text: "bắt đầu".into(),
        io: owned_io.clone(),
        cancel: owned_io.cancel.clone(),
        session_policy: None,
        audit: Some(audit.clone()),
        channel: "cli",
        skills_index: "",
        permissions: &perms,
        project: "default",
        alerts: None,
        checkpoints: None,
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn hook_pre_blocks_tool_call_without_confirm_and_writes_audit() {
    let (probe, _dir, reg) = probe(Risk::Safe, false);
    let audit_dir = tempfile::tempdir().unwrap();
    let audit = Arc::new(AuditLog::open(audit_dir.path()).unwrap());
    let config = cfg_with_hooks(
        5,
        vec![hook(
            HookPhase::Pre,
            "probe",
            "echo 'cấm probe' >&2; exit 2",
        )],
    );
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    turn_audited(
        vec![tool_resp(vec![probe_call("t1")]), text_resp("đã hiểu")],
        &reg,
        &io,
        &store,
        &config,
        &audit,
    )
    .await;
    // Tool KHÔNG chạy và KHÔNG hỏi xác nhận — hook chặn trước `decide()`.
    assert_eq!(probe.count(), 0);
    assert_eq!(io.confirm_count.load(Ordering::SeqCst), 0);
    let messages = tool_messages(&store).await;
    assert_eq!(messages.len(), 1);
    assert!(messages[0].is_error);
    let text = messages[0].text.as_deref().unwrap_or("");
    assert!(text.contains("bị chặn"), "{text}");
    assert!(text.contains("cấm probe"), "{text}");
    // Audit: entry riêng của hook + entry chính của tool bị deny bởi hook.
    let content = std::fs::read_to_string(audit.path()).unwrap();
    assert!(content.contains("\"hook_pre\""), "{content}");
    assert!(
        content.contains("\"decided_by\":\"hook:probe\""),
        "{content}"
    );
    assert!(content.contains("\"decision\":\"deny\""), "{content}");
}

#[tokio::test]
async fn hook_post_appends_stdout_to_tool_result() {
    let (_probe, _dir, reg) = probe(Risk::Safe, false);
    let config = cfg_with_hooks(
        5,
        vec![hook(HookPhase::Post, "probe", "echo 'đã qua hook'")],
    );
    let io = TestIo::allow_all();
    let store = MemoryStore::new();
    turn(
        vec![tool_resp(vec![probe_call("t1")]), text_resp("xong")],
        &reg,
        &io,
        &store,
        &config,
    )
    .await
    .unwrap();
    let messages = tool_messages(&store).await;
    assert_eq!(messages.len(), 1);
    assert!(!messages[0].is_error);
    let text = messages[0].text.as_deref().unwrap_or("");
    assert!(text.contains("ok-probe"), "{text}");
    assert!(text.contains("\n[hook] đã qua hook"), "{text}");
}

#[tokio::test]
async fn hook_does_not_run_for_unmatched_tool() {
    let (probe, _dir, reg) = probe(Risk::Safe, false);
    let config = cfg_with_hooks(5, vec![hook(HookPhase::Pre, "write_file", "exit 2")]);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    turn(
        vec![tool_resp(vec![probe_call("t1")]), text_resp("xong")],
        &reg,
        &io,
        &store,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(probe.count(), 1);
    let messages = tool_messages(&store).await;
    assert_eq!(messages.len(), 1);
    assert!(!messages[0].is_error);
}

#[tokio::test]
async fn hook_pre_block_twice_same_args_gets_repeat_hint() {
    let (probe, _dir, reg) = probe(Risk::Safe, false);
    let config = cfg_with_hooks(5, vec![hook(HookPhase::Pre, "", "exit 2")]);
    let io = TestIo::new(None);
    let store = MemoryStore::new();
    turn(
        vec![
            tool_resp(vec![probe_call("t1")]),
            tool_resp(vec![probe_call("t2")]),
            text_resp("dừng"),
        ],
        &reg,
        &io,
        &store,
        &config,
    )
    .await
    .unwrap();
    assert_eq!(probe.count(), 0);
    let messages = tool_messages(&store).await;
    assert_eq!(messages.len(), 2);
    let first = messages[0].text.as_deref().unwrap_or("");
    let second = messages[1].text.as_deref().unwrap_or("");
    assert!(!first.contains("[Gợi ý]"), "{first}");
    assert!(second.contains("[Gợi ý]"), "{second}");
}
