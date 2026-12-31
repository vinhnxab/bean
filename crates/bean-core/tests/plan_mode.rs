//! Test plan mode (D30) — gate fail-closed chặn tool ghi đến khi người dùng duyệt
//! kế hoạch; mọi kịch bản dùng provider dựng sẵn, không mạng (agents.md mục 20).
//!
//! Kịch bản:
//! 1. Khoá: tool `Confirm` bị chặn **trước khi chạy** (không hỏi confirm), tool
//!    result lỗi nhắc "PLAN MODE"; tool `Safe` vẫn chạy bình thường.
//! 2. Flow đầy đủ: `update_plan` → `request_plan_approval` (Allow) → tool ghi chạy
//!    được; prompt duyệt dựng từ kế hoạch `update_plan` gần nhất, không có tuỳ chọn
//!    "cho phép cả phiên".
//! 3. Deny ⇒ tool ghi vẫn bị chặn.
//! 4. Ngoài plan mode `request_plan_approval` vô nghĩa — trả lỗi (fail-closed).
//! 5. System prompt nêu "PLAN MODE" khi bật và không nêu khi tắt.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, Mutex as StdMutex};

use async_trait::async_trait;
use bean_core::agent::AgentError;
use bean_core::run_io::{ConfirmAsk, Decision, RunIo};
use bean_core::store::MemoryStore;
use bean_core::{RunTurnArgs, run_turn};
use bean_llm::{ChatRequest, LlmError, LlmProvider};
use bean_memory::traits::*;
use bean_security::CapWorkspace;
use bean_tools::builtin::plan;
use bean_tools::{Tool, ToolCtx, ToolError, ToolRegistry, ToolSpec};
use bean_types::{Config, LlmResponse, Risk, RolePermissions, SessionId, ToolCall};
use tokio_util::sync::CancellationToken;

/// Provider trả kịch bản response lần lượt; ghi lại system prompt từng lượt gọi
/// (test 5 assert hướng dẫn plan mode có trong system prompt).
#[derive(Debug)]
struct Script {
    responses: Vec<LlmResponse>,
    cursor: AtomicUsize,
    systems: Arc<StdMutex<Vec<String>>>,
}

#[async_trait]
impl LlmProvider for Script {
    async fn chat(&self, req: ChatRequest<'_>) -> Result<LlmResponse, LlmError> {
        self.systems.lock().unwrap().push(req.system.to_string());
        let i = self.cursor.fetch_add(1, Ordering::SeqCst);
        self.responses
            .get(i)
            .cloned()
            .ok_or_else(|| LlmError::FakeScript(format!("hết kịch bản tại lượt {i}")))
    }

    fn name(&self) -> &'static str {
        "script"
    }
}

/// Tool đếm số lần được **thực thi** — phân biệt "bị gate chặn" (count == 0) với
/// "chạy thật". Rủi ro cấu hình được: Safe mô phỏng tool đọc, Confirm mô phỏng ghi.
struct Probe {
    risk: Risk,
    calls: AtomicUsize,
}

impl Probe {
    fn safe() -> Arc<Self> {
        Self::with_risk(Risk::Safe)
    }

    fn confirm() -> Arc<Self> {
        Self::with_risk(Risk::Confirm)
    }

    fn with_risk(risk: Risk) -> Arc<Self> {
        Arc::new(Self {
            risk,
            calls: AtomicUsize::new(0),
        })
    }

    fn count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Tool for Probe {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "probe",
            "tool test plan mode",
            serde_json::json!({"type": "object"}),
        )
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        self.risk
    }

    async fn call(&self, _ctx: &ToolCtx, _args: serde_json::Value) -> Result<String, ToolError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok("ok-probe".into())
    }
}

/// `RunIo` ghi nhận confirm/prompt như harness `agent_loop.rs` — đủ cho plan mode.
struct TestIo {
    decision: Option<Decision>,
    confirm_count: Arc<AtomicUsize>,
    allow_in_session_flags: Arc<Mutex<Vec<bool>>>,
    prompts: Arc<Mutex<Vec<String>>>,
    plans: Arc<Mutex<Vec<Vec<bean_types::PlanStep>>>>,
}

impl Clone for TestIo {
    fn clone(&self) -> Self {
        Self {
            decision: self.decision,
            confirm_count: Arc::clone(&self.confirm_count),
            allow_in_session_flags: Arc::clone(&self.allow_in_session_flags),
            prompts: Arc::clone(&self.prompts),
            plans: Arc::clone(&self.plans),
        }
    }
}

impl TestIo {
    fn new(decision: Option<Decision>) -> Self {
        Self {
            decision,
            confirm_count: Arc::new(AtomicUsize::new(0)),
            allow_in_session_flags: Arc::new(Mutex::new(Vec::new())),
            prompts: Arc::new(Mutex::new(Vec::new())),
            plans: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn allow_all() -> Self {
        Self::new(Some(Decision::Allow))
    }

    fn prompts(&self) -> Vec<String> {
        self.prompts.lock().unwrap().clone()
    }

    fn flags(&self) -> Vec<bool> {
        self.allow_in_session_flags.lock().unwrap().clone()
    }

    fn plans(&self) -> Vec<Vec<bean_types::PlanStep>> {
        self.plans.lock().unwrap().clone()
    }
}

#[async_trait]
impl RunIo for TestIo {
    fn on_text(&self, _text: &str) {}

    fn on_tool_start(&self, _id: &str, _tool: &str, _risk: Risk, _summary: &str, _args: &str) {}

    fn on_tool_end(&self, _id: &str, _tool: &str, _ok: bool, _output: &str) {}

    fn on_plan(&self, steps: &[bean_types::PlanStep]) {
        self.plans.lock().unwrap().push(steps.to_vec());
    }

    async fn confirm(&self, ask: ConfirmAsk<'_>) -> Option<Decision> {
        self.confirm_count.fetch_add(1, Ordering::SeqCst);
        self.allow_in_session_flags
            .lock()
            .unwrap()
            .push(ask.allow_in_session);
        self.prompts.lock().unwrap().push(ask.prompt.to_string());
        self.decision
    }

    fn cancel_token(&self) -> &CancellationToken {
        static NEVER_CANCELLED: std::sync::OnceLock<CancellationToken> = std::sync::OnceLock::new();
        NEVER_CANCELLED.get_or_init(CancellationToken::new)
    }
}

fn cfg() -> Config {
    let mut c = Config::default();
    c.agent.max_steps = 8;
    c.security.tool_timeout_seconds = 5;
    c
}

fn text_resp(t: &str) -> LlmResponse {
    LlmResponse::text_only(t)
}

fn tool_resp(calls: Vec<ToolCall>) -> LlmResponse {
    LlmResponse::with_tool_calls(calls)
}

fn plan_call(id: &str, titles: &[&str]) -> ToolCall {
    let steps: Vec<serde_json::Value> = titles
        .iter()
        .map(|title| serde_json::json!({"title": title, "status": "pending"}))
        .collect();
    ToolCall::new(id, plan::PLAN_TOOL, serde_json::json!({ "steps": steps }))
}

fn approval_call(id: &str) -> ToolCall {
    ToolCall::new(id, plan::APPROVAL_TOOL, serde_json::json!({}))
}

fn probe_call(id: &str) -> ToolCall {
    ToolCall::new(id, "probe", serde_json::json!({}))
}

/// Registry gồm `probe` + hai tool plan (`update_plan`, `request_plan_approval`)
/// trên workspace tạm — như đường chạy thật nơi cả ba tool cùng tồn tại.
fn registry_with_probe(probe: Arc<Probe>) -> (tempfile::TempDir, ToolRegistry) {
    let dir = tempfile::tempdir().unwrap();
    let ws = Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap());
    let mut reg = ToolRegistry::with_workspace(ws);
    reg.register(probe).unwrap();
    reg.register(plan::tool()).unwrap();
    reg.register(plan::approval_tool()).unwrap();
    (dir, reg)
}

/// System prompt của từng lượt LLM trong một run — trả về cùng `turn()` để test
/// assert trên dữ liệu **của chính lượt nó**. (Trước đây harness dùng static dùng
/// chung giữa các test chạy song song: `last_system_of_last_run()` đọc nhầm run
/// của test khác và fail bất định.)
type CapturedSystems = Arc<StdMutex<Vec<String>>>;

/// Chạy một lượt với `plan_mode` cấu hình được; trả text cuối của run và các
/// system prompt mà provider nhận được.
async fn turn(
    responses: Vec<LlmResponse>,
    registry: &ToolRegistry,
    io: &TestIo,
    store: &MemoryStore,
    plan_mode: bool,
) -> Result<(String, CapturedSystems), AgentError> {
    let systems: CapturedSystems = Arc::new(StdMutex::new(Vec::new()));
    let provider = Script {
        responses,
        cursor: AtomicUsize::new(0),
        systems: Arc::clone(&systems),
    };
    let owned_io = Arc::new(io.clone());
    let mut perms = RolePermissions::unrestricted("test");
    if plan_mode {
        perms = perms.require_plan_approval();
    }

    let final_text = run_turn(RunTurnArgs {
        subagents: None,
        store,
        registry,
        llm: &provider,
        config: &cfg(),
        session: SessionId::new(1),
        user_image: None,
        user_text: "bắt đầu".into(),
        io: owned_io.clone(),
        cancel: owned_io.cancel_token().clone(),
        session_policy: None,
        audit: None,
        channel: "cli",
        skills_index: "",
        permissions: &perms,
        project: "default",
        alerts: None,
        checkpoints: None,
    })
    .await?;
    Ok((final_text, systems))
}

/// `run_turn` tool result mới nhất của phiên (nội dung `is_error`).
async fn last_tool_texts(store: &MemoryStore) -> Vec<(bool, String)> {
    let history = store.history(SessionId::new(1), None, 0).await.unwrap();
    history
        .into_iter()
        .filter_map(|m| {
            m.tool_call_id
                .map(|_| (m.is_error, m.text.clone().unwrap_or_default()))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// 1. Gate khoá: tool Confirm bị chặn trước khi chạy, Safe vẫn chạy.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn plan_mode_blocks_confirm_tools_before_execution() {
    let probe = Probe::confirm();
    let (_dir, reg) = registry_with_probe(probe.clone());
    let io = TestIo::new(None); // không ai phản hồi confirm — nhưng gate không hỏi
    let store = MemoryStore::new();

    let (final_text, _systems_unused) = turn(
        vec![tool_resp(vec![probe_call("t1")]), text_resp("dừng ở gate")],
        &reg,
        &io,
        &store,
        true,
    )
    .await
    .unwrap();

    // Tool chưa từng chạy và cũng không được hỏi confirm (gate chặn trước).
    assert_eq!(
        probe.count(),
        0,
        "tool Confirm không được chạy trong plan mode"
    );
    assert_eq!(io.confirm_count.load(Ordering::SeqCst), 0);
    // Tool result lỗi nhắc model về plan mode để tự đổi hướng.
    let tools = last_tool_texts(&store).await;
    assert!(
        tools
            .iter()
            .any(|(is_error, text)| *is_error && text.contains("PLAN MODE")),
        "tool result phải chứa 'PLAN MODE': {tools:?}"
    );
    assert!(final_text.contains("dừng"));
}

#[tokio::test]
async fn plan_mode_allows_safe_tools() {
    let probe = Probe::safe();
    let (_dir, reg) = registry_with_probe(probe.clone());
    let io = TestIo::allow_all();
    let store = MemoryStore::new();

    let _systems = turn(
        vec![tool_resp(vec![probe_call("t1")]), text_resp("xong")],
        &reg,
        &io,
        &store,
        true,
    )
    .await
    .unwrap();

    assert_eq!(probe.count(), 1, "tool Safe không bị gate chặn");
}

// ---------------------------------------------------------------------------
// 2. Flow đầy đủ: update_plan → xin duyệt (Allow) → tool ghi chạy được.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn plan_approval_unlocks_writes_and_uses_plan_prompt() {
    let probe = Probe::confirm();
    let (_dir, reg) = registry_with_probe(probe.clone());
    let io = TestIo::allow_all();
    let store = MemoryStore::new();

    let _systems = turn(
        vec![
            tool_resp(vec![plan_call(
                "p1",
                &["Nghiên cứu code", "Viết bản vá", "Chạy test"],
            )]),
            tool_resp(vec![approval_call("p2")]),
            tool_resp(vec![probe_call("t1")]),
            text_resp("hoàn thành"),
        ],
        &reg,
        &io,
        &store,
        true,
    )
    .await
    .unwrap();

    // Kế hoạch đã được phát cho UI (on_plan) đúng danh sách bước.
    let plans = io.plans();
    assert_eq!(plans.len(), 1, "on_plan phát đúng 1 lần: {plans:?}");
    assert_eq!(plans[0].len(), 3);
    assert_eq!(plans[0][0].title, "Nghiên cứu code");

    // Prompt duyệt dựng từ kế hoạch update_plan gần nhất — model không tự bịa.
    let prompts = io.prompts();
    assert_eq!(prompts.len(), 2, "1 lần xin duyệt + 1 lần confirm tool ghi");
    assert!(
        prompts[0].contains("Nghiên cứu code") && prompts[0].contains("Chạy test"),
        "prompt duyệt phải liệt kê các bước: {}",
        prompts[0]
    );
    // D30: duyệt kế hoạch là quyết định một lần — không có tuỳ chọn "cho phép cả phiên".
    assert!(
        !io.flags()[0],
        "xin duyệt kế hoạch không được có allow_in_session"
    );
    // Sau duyệt, tool ghi vẫn xin xác nhận riêng của nó như bình thường.
    assert!(
        io.flags()[1],
        "confirm tool ghi thường vẫn giữ tuỳ chọn trong phiên"
    );

    assert_eq!(probe.count(), 1, "tool ghi chạy được sau khi duyệt");
}

#[tokio::test]
async fn plan_rejection_keeps_writes_blocked() {
    let probe = Probe::confirm();
    let (_dir, reg) = registry_with_probe(probe.clone());
    let io = TestIo::new(Some(Decision::Deny));
    let store = MemoryStore::new();

    let _systems = turn(
        vec![
            tool_resp(vec![plan_call("p1", &["Bước A"])]),
            tool_resp(vec![approval_call("p2")]),
            tool_resp(vec![probe_call("t1")]),
            text_resp("dừng"),
        ],
        &reg,
        &io,
        &store,
        true,
    )
    .await
    .unwrap();

    assert_eq!(
        io.confirm_count.load(Ordering::SeqCst),
        1,
        "chỉ hỏi duyệt, không hỏi tool"
    );
    assert_eq!(
        probe.count(),
        0,
        "từ chối kế hoạch ⇒ tool ghi vẫn bị gate chặn"
    );
    let tools = last_tool_texts(&store).await;
    assert!(
        tools
            .iter()
            .any(|(is_error, text)| *is_error && text.contains("PLAN MODE")),
        "tool result sau deny phải là lỗi 'PLAN MODE': {tools:?}"
    );
}

// ---------------------------------------------------------------------------
// 3. Ngoài plan mode: tool xin duyệt vô nghĩa (fail-closed).
// ---------------------------------------------------------------------------

#[tokio::test]
async fn approval_request_outside_plan_mode_fails() {
    let probe = Probe::confirm();
    let (_dir, reg) = registry_with_probe(probe.clone());
    let io = TestIo::allow_all();
    let store = MemoryStore::new();

    let _systems = turn(
        vec![tool_resp(vec![approval_call("p1")]), text_resp("hiểu rồi")],
        &reg,
        &io,
        &store,
        false,
    )
    .await
    .unwrap();

    assert_eq!(
        io.confirm_count.load(Ordering::SeqCst),
        0,
        "không hỏi duyệt ngoài plan mode"
    );
    let tools = last_tool_texts(&store).await;
    assert!(
        tools
            .iter()
            .any(|(is_error, text)| *is_error && text.contains("plan mode")),
        "tool result phải giải thích tool chỉ dùng trong plan mode: {tools:?}"
    );
}

// ---------------------------------------------------------------------------
// 4. System prompt nêu PLAN MODE đúng khi bật/tắt.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn system_prompt_includes_plan_mode_instructions() {
    let probe = Probe::safe();
    let (_dir, reg) = registry_with_probe(probe);
    let store = MemoryStore::new();

    let (_, systems_on) = turn(
        vec![text_resp("ok")],
        &reg,
        &TestIo::allow_all(),
        &store,
        true,
    )
    .await
    .unwrap();
    let prompt_on = systems_on
        .lock()
        .unwrap()
        .first()
        .cloned()
        .unwrap_or_default();
    assert!(
        prompt_on.contains("PLAN MODE"),
        "system prompt phải nêu plan mode khi bật: {prompt_on}"
    );

    let (_, systems_off) = turn(
        vec![text_resp("ok")],
        &reg,
        &TestIo::allow_all(),
        &store,
        false,
    )
    .await
    .unwrap();
    let prompt_off = systems_off
        .lock()
        .unwrap()
        .first()
        .cloned()
        .unwrap_or_default();
    assert!(
        !prompt_off.contains("PLAN MODE"),
        "system prompt không được nêu plan mode khi tắt: {prompt_off}"
    );
}
