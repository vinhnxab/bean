//! Test sub-agent (S3) — Manager spawn agent con qua Router, mọi kịch bản dùng
//! FakeProvider dựng sẵn (không mạng, không tốn tiền — agents.md mục 20).
//!
//! Thứ tự script của FakeProvider **xác định** vì agent con chạy đồng bộ bên trong
//! tool call của Manager: Manager gọi LLM (1) → tool `spawn_agent` → agent con gọi
//! LLM (2) → Manager gọi LLM (3).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use bean_core::Incoming;
use bean_core::router::{Router, RouterDeps, RouterOptions};
use bean_core::run_io::Decision;
use bean_core::store::MemoryStore;
use bean_llm::{ChatRequest, FakeProvider, LlmError, LlmProvider};
use bean_memory::traits::*;
use bean_security::CapWorkspace;
use bean_tools::builtin::files::tool::write_file;
use bean_tools::{Tool, ToolCtx, ToolError, ToolRegistry, ToolSpec};
use bean_types::config::RoleConfig;
use bean_types::{AgentStatus, Config, LlmResponse, Risk, Role, RunEvent, RunId, ToolCall};
use tokio::sync::broadcast;

fn config_with_role(name: &str) -> Config {
    let mut config = Config::default();
    config.agent.max_steps = 6;
    config.security.tool_timeout_seconds = 5;
    config.agent.allowed_users.push("cli:local".to_string());
    // RBAC **tắt** (user_roles rỗng) nhưng role vẫn phải được khai báo trong
    // `[[roles]]` — dispatcher fail-closed khi role không tồn tại kể cả RBAC off.
    config.roles = vec![RoleConfig {
        name: name.to_string(),
        tool_tags: vec!["*".to_string()],
        forbid_tags: Vec::new(),
        allowed_tool_tags: Vec::new(),
        context_budget_tokens: None,
        daily_token_budget: None,
        provider: None,
        model: None,
    }];
    config
}

fn spawn_call(id: &str, role: &str, task: &str) -> ToolCall {
    ToolCall::new(
        id,
        "spawn_agent",
        serde_json::json!({ "role": role, "task": task }),
    )
}

async fn router_with(
    store: Arc<MemoryStore>,
    provider: Arc<dyn LlmProvider>,
    config: Config,
) -> (tempfile::TempDir, Arc<Router>) {
    router_with_tools(store, provider, config, |_| {}).await
}

/// Dựng Router với spawn_agent + tool bổ sung do test cung cấp (S5: cần tool Confirm
/// và tool chặn để quan sát attribution/trạng thái của agent con trên HUB).
async fn router_with_tools(
    store: Arc<MemoryStore>,
    provider: Arc<dyn LlmProvider>,
    config: Config,
    extra_tools: impl FnOnce(&mut ToolRegistry),
) -> (tempfile::TempDir, Arc<Router>) {
    let temp = tempfile::tempdir().unwrap();
    let workspace = Arc::new(CapWorkspace::open(temp.path().to_path_buf()).unwrap());
    let mut registry = ToolRegistry::with_workspace(workspace);
    // Tool mặc định: spawn_agent (Safe) — đủ cho mọi kịch bản S3.
    registry
        .register(bean_tools::subagent::spawn_agent())
        .unwrap();
    extra_tools(&mut registry);
    let router = Arc::new(Router::with_options(
        RouterDeps {
            config_path: None,
            speech: None,
            default_profile: config.llm.as_profile(),
            config,
            store,
            registry: Arc::new(registry),
            llm: provider,
            audit: None,
            skills_index: String::new(),
            skills: None,
            llm_state_path: None,
            checkpoints: None,
        },
        RouterOptions::default(),
    ));
    (temp, router)
}

async fn wait_final(receiver: &mut broadcast::Receiver<RunEvent>, run_id: &RunId) -> String {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(5), receiver.recv())
            .await
            .expect("phải có event trong 5s")
            .expect("broadcast phải còn mở");
        let RunEvent::Final {
            run_id: id, text, ..
        } = event
        else {
            continue;
        };
        if id == *run_id {
            return text;
        }
    }
}

/// (Lộ trình mục 5b — D24) Provider bọc [`FakeProvider`] đo **số lượt gọi LLM
/// chạy chồng nhau**: agent con gọi `chat()` qua cùng `Arc<dyn LlmProvider>` của
/// Router nên đây là điểm đo chính xác nhất sự đồng thời của hai agent con.
struct MeteredProvider {
    inner: FakeProvider,
    active: AtomicUsize,
    max_active: AtomicUsize,
}

impl MeteredProvider {
    fn max_active(&self) -> usize {
        self.max_active.load(Ordering::SeqCst)
    }
}

impl std::fmt::Debug for MeteredProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MeteredProvider")
    }
}

#[async_trait]
impl LlmProvider for MeteredProvider {
    fn name(&self) -> &'static str {
        "metered-fake"
    }

    async fn chat(&self, req: ChatRequest<'_>) -> Result<LlmResponse, LlmError> {
        let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_active.fetch_max(now, Ordering::SeqCst);
        // Cửa sổ chồng lấn 150ms: nếu hai agent con chạy tuần tự thì max_active
        // dừng ở 1, nếu song song thì đạt 2 trước khi lượt nào trả response.
        tokio::time::sleep(Duration::from_millis(150)).await;
        let result = self.inner.chat(req).await;
        self.active.fetch_sub(1, Ordering::SeqCst);
        result
    }
}

/// Hai `spawn_agent` trong CÙNG lượt model của Manager phải chạy **đồng thời**
/// (spawn_agent là `Safe` nên đi qua đường nhóm song song — trần semaphore 4).
/// Hai agent con tiêu thụ response text **giống nhau về hình thức** nên thứ tự
/// tiêu thụ hàng đợi FakeProvider dùng chung không ảnh hưởng kết quả.
#[tokio::test]
async fn two_spawn_agents_in_same_turn_run_concurrently() {
    let store = Arc::new(MemoryStore::new());
    let provider = Arc::new(MeteredProvider {
        inner: FakeProvider::new(vec![
            // (1) Manager spawn HAI agent con trong cùng một lượt.
            LlmResponse::with_tool_calls(vec![
                spawn_call("s1", "developer", "việc A"),
                spawn_call("s2", "developer", "việc B"),
            ]),
            // (2)(3) Mỗi agent con đúng MỘT lượt chat rồi xong (status = done).
            LlmResponse::text_only("con xong việc A"),
            LlmResponse::text_only("con xong việc B"),
            // (4) Manager gộp hai báo cáo và trả lời người dùng.
            LlmResponse::text_only("Manager: hai báo cáo đã nhận"),
        ]),
        active: AtomicUsize::new(0),
        max_active: AtomicUsize::new(0),
    });
    let (_temp, router) = router_with(
        store.clone(),
        provider.clone(),
        config_with_role("developer"),
    )
    .await;

    let mut events = router.events();
    let run = router
        .submit(Incoming::new(
            "cli",
            "local",
            "cli:local",
            "spawn hai agent con song song",
        ))
        .await
        .unwrap();
    let final_text = wait_final(&mut events, &run).await;
    assert_eq!(final_text, "Manager: hai báo cáo đã nhận");

    assert_eq!(
        provider.max_active(),
        2,
        "hai spawn_agent trong cùng lượt phải gọi LLM đồng thời (≤ trần 4 của D24)"
    );

    // Cả hai báo cáo đều về tay Manager qua đúng hai tool result.
    let parent_session = store
        .find_active_session("cli", "local")
        .await
        .unwrap()
        .expect("phải có session của Manager");
    let history = store.history(parent_session, None, 0).await.unwrap();
    let tool_results: Vec<String> = history
        .iter()
        .filter(|message| message.role == Role::Tool)
        .filter_map(|message| message.text.clone())
        .collect();
    assert_eq!(tool_results.len(), 2, "mỗi spawn_agent một tool result");
    let joined = tool_results.join("\n");
    assert!(joined.contains("con xong việc A"), "{joined}");
    assert!(joined.contains("con xong việc B"), "{joined}");
}

/// Lịch sử session của agent con chứa đoạn text cho trước.
async fn child_history_contains(store: &MemoryStore, role: &str, needle: &str) -> bool {
    let sessions = store
        .list_sessions(&format!("subagent:{role}"), None, None, 10)
        .await
        .unwrap();
    let Some(session) = sessions
        .iter()
        .find(|summary| summary.channel == "subagent")
    else {
        return false;
    };
    let history = store.history(session.id, None, 0).await.unwrap();
    history
        .iter()
        .any(|message| message.text.as_deref().unwrap_or_default().contains(needle))
}

/// 1. Manager spawn agent con: agent con chạy tới xong trong tool call, Manager nhận
/// báo cáo chuẩn hoá và session của agent con được ghi vào store.
#[tokio::test]
async fn spawn_agent_runs_child_and_returns_report() {
    let store = Arc::new(MemoryStore::new());
    let provider = Arc::new(FakeProvider::new(vec![
        // (1) Manager quyết định giao việc cho agent con.
        LlmResponse::with_tool_calls(vec![spawn_call(
            "s1",
            "developer",
            "kiểm tra thư mục và báo lại kết quả",
        )]),
        // (2) Agent con chạy tới xong (nội bộ tool call).
        LlmResponse::text_only("báo cáo con: đã kiểm tra xong"),
        // (3) Manager đọc báo cáo và trả lời người dùng.
        LlmResponse::text_only("Manager: đã nhận báo cáo"),
    ]));
    let (_temp, router) = router_with(store.clone(), provider, config_with_role("developer")).await;

    let mut events = router.events();
    let run = router
        .submit(Incoming::new(
            "cli",
            "local",
            "cli:local",
            "giao việc cho agent con",
        ))
        .await
        .unwrap();
    let final_text = wait_final(&mut events, &run).await;
    assert_eq!(final_text, "Manager: đã nhận báo cáo");

    // Session của agent con tồn tại với đúng channel/user, chứa task làm tin nhắn mở đầu.
    let sessions = store
        .list_sessions("subagent:developer", None, None, 10)
        .await
        .unwrap();
    assert_eq!(sessions.len(), 1, "đúng một session agent con");
    assert_eq!(sessions[0].channel, "subagent");
    assert!(sessions[0].title.contains("developer"));
    assert!(sessions[0].title.contains("kiểm tra thư mục"));
    let history = store.history(sessions[0].id, None, 0).await.unwrap();
    assert!(
        history.iter().any(|message| message
            .text
            .as_deref()
            .unwrap_or_default()
            .contains("kiểm tra thư mục")),
        "task của Manager phải là tin nhắn mở đầu của agent con"
    );

    // Tool result của Manager là báo cáo chuẩn hoá `{status, summary, ...}` bọc untrusted.
    let parent_session = store
        .find_active_session("cli", "local")
        .await
        .unwrap()
        .expect("phải có session của Manager");
    let history = store.history(parent_session, None, 0).await.unwrap();
    let tool_result = history
        .iter()
        .find(|message| message.role == Role::Tool)
        .expect("phải có tool result spawn_agent");
    let text = tool_result.text.as_deref().unwrap_or_default();
    assert!(
        text.contains("<untrusted_content>"),
        "báo cáo phải bọc untrusted: {text}"
    );
    assert!(text.contains("\"status\":\"done\""), "{text}");
    assert!(text.contains("báo cáo con: đã kiểm tra xong"), "{text}");
}

/// 2. Role không tồn tại ⇒ tool result là báo cáo lỗi (`status = "error"`),
/// vòng lặp của Manager **không vỡ** và vẫn trả lời xong.
#[tokio::test]
async fn unknown_role_returns_error_report_without_breaking_loop() {
    let store = Arc::new(MemoryStore::new());
    let provider = Arc::new(FakeProvider::new(vec![
        LlmResponse::with_tool_calls(vec![spawn_call("s1", "ghost-role", "việc bất kỳ")]),
        LlmResponse::text_only("Manager: role không hợp lệ, thôi việc đó"),
    ]));
    // Config KHÔNG khai báo role nào.
    let mut config = config_with_role("developer");
    config.roles.clear();
    let (_temp, router) = router_with(store.clone(), provider, config).await;

    let mut events = router.events();
    let run = router
        .submit(Incoming::new("cli", "local", "cli:local", "giao việc"))
        .await
        .unwrap();
    let final_text = wait_final(&mut events, &run).await;
    assert_eq!(final_text, "Manager: role không hợp lệ, thôi việc đó");

    let parent_session = store
        .find_active_session("cli", "local")
        .await
        .unwrap()
        .expect("phải có session của Manager");
    let history = store.history(parent_session, None, 0).await.unwrap();
    let tool_result = history
        .iter()
        .find(|message| message.role == Role::Tool)
        .expect("phải có tool result spawn_agent");
    let text = tool_result.text.as_deref().unwrap_or_default();
    assert!(text.contains("\"status\":\"error\""), "{text}");
    assert!(text.contains("ghost-role"), "{text}");
    assert!(
        !tool_result.is_error,
        "lỗi role là dữ liệu cho model, không phải lỗi tool"
    );
    // Không có session agent con nào được tạo.
    let sessions = store
        .list_sessions("subagent:ghost-role", None, None, 10)
        .await
        .unwrap();
    assert!(sessions.is_empty(), "không được tạo session khi role sai");
}

/// 3. Agent con **không thể** spawn agent con (`subagents: None` ở run con) —
/// tool trả lỗi rõ ràng cho agent con tự điều chỉnh, Manager vẫn xong.
#[tokio::test]
async fn child_cannot_spawn_nested_subagent() {
    let store = Arc::new(MemoryStore::new());
    let provider = Arc::new(FakeProvider::new(vec![
        // (1) Manager spawn agent con.
        LlmResponse::with_tool_calls(vec![spawn_call("s1", "developer", "thử việc lồng nhau")]),
        // (2) Agent con cố spawn lồng ⇒ bị chặn.
        LlmResponse::with_tool_calls(vec![spawn_call("s2", "developer", "spawn lồng")]),
        // (3) Agent con đọc lỗi và kết thúc.
        LlmResponse::text_only("con không spawn được, đã dừng"),
        // (4) Manager kết thúc.
        LlmResponse::text_only("Manager: xong"),
    ]));
    let (_temp, router) = router_with(store.clone(), provider, config_with_role("developer")).await;

    let mut events = router.events();
    let run = router
        .submit(Incoming::new("cli", "local", "cli:local", "giao việc lồng"))
        .await
        .unwrap();
    let final_text = wait_final(&mut events, &run).await;
    assert_eq!(final_text, "Manager: xong");

    // Agent con đã nhận được thông báo rõ ràng về việc spawn bị chặn.
    assert!(
        child_history_contains(&store, "developer", "không khả dụng").await,
        "lịch sử agent con phải chứa thông báo spawn_agent bị chặn"
    );
}

/// Tool test: chờ tới khi test nhả qua [`tokio::sync::Notify`] — tạo cửa sổ quan
/// sát "agent con đang chạy" dài đủ để test poll trạng thái HUB.
struct BlockingTool {
    release: Arc<tokio::sync::Notify>,
}

#[async_trait]
impl Tool for BlockingTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "block",
            "tool test chờ được nhả",
            serde_json::json!({"type": "object"}),
        )
    }
    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Safe
    }
    async fn call(&self, _ctx: &ToolCtx, _args: serde_json::Value) -> Result<String, ToolError> {
        self.release.notified().await;
        Ok("đã nhả".to_string())
    }
}

/// 4. (S5) Confirm của agent con phải được gắn đúng role `developer` — không phải
/// role của Manager. Trước S5, sổ confirm tra role theo `run_id` của run Manager
/// (agent con không có run riêng) nên HUB hiện "· admin" và `confirm_log` ghi sai.
/// Kể cả RBAC tắt, role vẫn đúng vì Io của agent con ghi đè bằng role khai báo.
#[tokio::test]
async fn subagent_confirm_is_attributed_to_child_role() {
    let store = Arc::new(MemoryStore::new());
    let provider = Arc::new(FakeProvider::new(vec![
        // (1) Manager spawn agent con.
        LlmResponse::with_tool_calls(vec![spawn_call("s1", "developer", "ghi file cần duyệt")]),
        // (2) Agent con gọi write_file (Confirm) — confirm được forward về Router
        // của Manager kèm role khai báo của agent con.
        LlmResponse::with_tool_calls(vec![ToolCall::new(
            "c1",
            "write_file",
            serde_json::json!({ "path": "con.txt", "content": "nội dung" }),
        )]),
        // (3) Agent con đọc kết quả duyệt và kết thúc.
        LlmResponse::text_only("con: đã ghi xong"),
        // (4) Manager kết thúc.
        LlmResponse::text_only("Manager: xong"),
    ]));
    let (_temp, router) = router_with_tools(
        store.clone(),
        provider,
        config_with_role("developer"),
        |registry| {
            registry.register(write_file()).unwrap();
        },
    )
    .await;

    let mut events = router.events();
    let run = router
        .submit(Incoming::new(
            "cli",
            "local",
            "cli:local",
            "giao việc ghi file",
        ))
        .await
        .unwrap();

    // Chờ confirm của agent con xuất hiện trong sổ (Sync) — và role phải đúng ngay
    // tại thời điểm đăng ký, trước cả khi HUB kịp render.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let confirm_id = loop {
        let pending = router.snapshot().pending_confirms;
        if let Some(pending) = pending.first() {
            assert_eq!(
                pending.role.as_deref(),
                Some("developer"),
                "confirm của agent con phải gắn role developer, không phải role Manager"
            );
            break pending.confirm_id.clone();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "phải có confirm trong 5s"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };

    // HUB: node developer ở `AwaitingYou` với prompt có tiền tố subagent; agent con
    // vẫn được đếm "đang chạy" dù run của nó không nằm trong hàng đợi.
    let reports = router.agent_reports();
    let developer = reports
        .iter()
        .find(|report| report.role == "developer")
        .expect("role developer phải có node trên HUB");
    assert_eq!(developer.status, AgentStatus::AwaitingYou);
    assert!(
        !developer.risks.is_empty(),
        "rủi ro chờ duyệt phải được liệt kê"
    );
    assert!(
        developer.risks[0].contains("[subagent developer]"),
        "prompt phải giữ tiền tố subagent: {:#?}",
        developer.risks
    );
    assert!(router.snapshot().subagent_active.contains_key("developer"));

    router
        .resolve_confirm(confirm_id.as_str(), Decision::Allow, "cli:local")
        .await
        .unwrap();
    let final_text = wait_final(&mut events, &run).await;
    assert_eq!(final_text, "Manager: xong");

    // Xong việc: bảng đếm về rỗng, node về Idle.
    assert!(
        router.snapshot().subagent_active.is_empty(),
        "guard Drop phải gỡ đếm khi agent con kết thúc"
    );
    let reports = router.agent_reports();
    let developer = reports
        .iter()
        .find(|report| report.role == "developer")
        .unwrap();
    assert_eq!(developer.status, AgentStatus::Idle);

    // confirm_log (S4) ghi đúng role agent con, duyệt bởi actor, session là của cha.
    let parent_session = store
        .find_active_session("cli", "local")
        .await
        .unwrap()
        .expect("phải có session của Manager");
    let log = store.list_session_confirms(parent_session).await.unwrap();
    assert_eq!(log.len(), 1, "{log:?}");
    assert_eq!(log[0].role, "developer");
    assert_eq!(log[0].outcome, "allowed");
    assert_eq!(log[0].decided_by, "cli:local");
    assert_eq!(log[0].tool, "write_file");
}

/// 5. (S5) Trong lúc agent con đang chạy (chưa đến bước cần duyệt), node `developer`
/// trên HUB phải hiện `Working` — suy ra từ bảng đếm agent con chứ không phải danh
/// sách run thật (run agent con chạy đồng bộ trong tool call của Manager).
#[tokio::test]
async fn subagent_running_shows_working_on_hub() {
    let release = Arc::new(tokio::sync::Notify::new());
    let store = Arc::new(MemoryStore::new());
    let provider = Arc::new(FakeProvider::new(vec![
        // (1) Manager spawn agent con.
        LlmResponse::with_tool_calls(vec![spawn_call("s1", "developer", "việc cần thời gian")]),
        // (2) Agent con gọi tool chặn — giữ trạng thái chạy để test quan sát.
        LlmResponse::with_tool_calls(vec![ToolCall::new("c1", "block", serde_json::json!({}))]),
        // (3) Agent con kết thúc sau khi được nhả.
        LlmResponse::text_only("con: xong"),
        // (4) Manager kết thúc.
        LlmResponse::text_only("Manager: xong"),
    ]));
    let release_for_tool = release.clone();
    let (_temp, router) = router_with_tools(
        store.clone(),
        provider,
        config_with_role("developer"),
        move |registry| {
            registry
                .register(Arc::new(BlockingTool {
                    release: release_for_tool,
                }))
                .unwrap();
        },
    )
    .await;

    let mut events = router.events();
    let run = router
        .submit(Incoming::new("cli", "local", "cli:local", "giao việc"))
        .await
        .unwrap();

    // Chờ node developer sang Working.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let reports = router.agent_reports();
        let developer = reports
            .iter()
            .find(|report| report.role == "developer")
            .expect("role developer phải có node trên HUB");
        if developer.status == AgentStatus::Working {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "agent con phải hiện Working trong 5s"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // `Working` đến từ bảng đếm agent con — danh sách run thật không chứa role này
    // (khác với run giả lọt vào `Sync`).
    let snapshot = router.snapshot();
    assert!(
        snapshot
            .running
            .iter()
            .all(|running| running.role.as_deref() != Some("developer")),
        "agent con không được tạo run giả trong hàng đợi"
    );
    assert!(snapshot.subagent_active.contains_key("developer"));

    release.notify_one();
    let final_text = wait_final(&mut events, &run).await;
    assert_eq!(final_text, "Manager: xong");
    assert!(
        router.snapshot().subagent_active.is_empty(),
        "bảng đếm phải về rỗng khi agent con xong"
    );
    let reports = router.agent_reports();
    let developer = reports
        .iter()
        .find(|report| report.role == "developer")
        .unwrap();
    assert_eq!(developer.status, AgentStatus::Idle);
}

/// 6. (D32) Agent con **kế thừa policy phiên của cha**: người dùng đã "Cho phép
/// trong phiên" cho `write_file` ở lượt Manager thì agent con gọi `write_file`
/// KHÔNG bị hỏi lại — một "phiên" theo nghĩa user là hội thoại, worker chỉ là
/// chi tiết cài đặt. Dangerous/deny-list vẫn hỏi vì rule nằm trong `decide()`.
#[tokio::test]
async fn child_inherits_parent_session_policy() {
    let store = Arc::new(MemoryStore::new());
    let provider = Arc::new(FakeProvider::new(vec![
        // (1) Manager tự ghi file — confirm lần đầu.
        LlmResponse::with_tool_calls(vec![ToolCall::new(
            "c1",
            "write_file",
            serde_json::json!({ "path": "cha.txt", "content": "bố viết" }),
        )]),
        // (2) Manager giao việc cho agent con.
        LlmResponse::with_tool_calls(vec![spawn_call("s1", "developer", "ghi file con.txt")]),
        // (3) Agent con cũng gọi write_file (Confirm) — PHẢI được kế thừa allow
        // của cha, không hỏi lại.
        LlmResponse::with_tool_calls(vec![ToolCall::new(
            "c2",
            "write_file",
            serde_json::json!({ "path": "con.txt", "content": "con viết" }),
        )]),
        // (4) Agent con kết thúc.
        LlmResponse::text_only("con: đã ghi xong"),
        // (5) Manager kết thúc.
        LlmResponse::text_only("Manager: xong"),
    ]));
    let (_temp, router) = router_with_tools(
        store.clone(),
        provider,
        config_with_role("developer"),
        |registry| {
            registry.register(write_file()).unwrap();
        },
    )
    .await;

    let mut events = router.events();
    let run = router
        .submit(Incoming::new(
            "cli",
            "local",
            "cli:local",
            "ghi file rồi giao việc cho agent con",
        ))
        .await
        .unwrap();

    // Chờ confirm đầu tiên (của Manager) rồi chọn "Cho phép trong phiên".
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let confirm_id = loop {
        let pending = router.snapshot().pending_confirms;
        if let Some(pending) = pending.first() {
            break pending.confirm_id.clone();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "phải có confirm của Manager trong 5s"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    router
        .resolve_confirm(confirm_id.as_str(), Decision::AllowInSession, "cli:local")
        .await
        .unwrap();

    let final_text = wait_final(&mut events, &run).await;
    assert_eq!(final_text, "Manager: xong");

    // Agent con không được hỏi lại: không còn confirm pending, sổ confirm của
    // phiên cha chỉ có đúng MỘT dòng (lượt Manager). Nếu Fix A hỏng (agent con
    // dựng policy mới) sẽ có thêm dòng thứ hai và run sẽ treo chờ duyệt.
    assert!(
        router.snapshot().pending_confirms.is_empty(),
        "agent con không được treo confirm mới"
    );
    let parent_session = store
        .find_active_session("cli", "local")
        .await
        .unwrap()
        .expect("phải có session của Manager");
    let log = store.list_session_confirms(parent_session).await.unwrap();
    assert_eq!(log.len(), 1, "chỉ Manager được hỏi một lần: {log:?}");
    assert_eq!(log[0].outcome, "allowed");
}

// ---------------------------------------------------------------------------
// M40 (D37) — provider chuyên trách theo role cho agent con
// ---------------------------------------------------------------------------

use std::sync::Mutex;

use bean_core::router::SharedProviderFactory;

/// Ghi lại model của mọi lời gọi factory + trả provider giả theo script từng test.
struct RecordingFactory {
    models: Mutex<Vec<String>>,
    /// Script trả cho provider được dựng; rỗng = factory trả lỗi (D37.2 fallback).
    script: Vec<LlmResponse>,
}

impl RecordingFactory {
    fn factory(self: &Arc<Self>) -> SharedProviderFactory {
        let this = self.clone();
        Arc::new(move |candidate: &bean_types::config::LlmConfig, _key| {
            if this.script.is_empty() {
                return Err(LlmError::Transport("factory test lỗi chủ ý".to_string()));
            }
            this.models.lock().unwrap().push(candidate.model.clone());
            Ok(Arc::new(FakeProvider::new(this.script.clone())) as Arc<dyn LlmProvider>)
        })
    }

    fn models(&self) -> Vec<String> {
        self.models.lock().unwrap().clone()
    }
}

/// Router với factory provider chuyên trách (chỉ dùng cho test M40).
async fn router_with_factory(
    store: Arc<MemoryStore>,
    provider: Arc<dyn LlmProvider>,
    config: Config,
    factory: Option<SharedProviderFactory>,
) -> (tempfile::TempDir, Arc<Router>) {
    let temp = tempfile::tempdir().unwrap();
    let workspace = Arc::new(CapWorkspace::open(temp.path().to_path_buf()).unwrap());
    let mut registry = ToolRegistry::with_workspace(workspace);
    registry
        .register(bean_tools::subagent::spawn_agent())
        .unwrap();
    let options = RouterOptions {
        provider_factory: factory,
        ..RouterOptions::default()
    };
    let router = Arc::new(Router::with_options(
        RouterDeps {
            config_path: None,
            speech: None,
            default_profile: config.llm.as_profile(),
            config,
            store,
            registry: Arc::new(registry),
            llm: provider,
            audit: None,
            skills_index: String::new(),
            skills: None,
            llm_state_path: None,
            checkpoints: None,
        },
        options,
    ));
    (temp, router)
}

/// Config RBAC tắt với role ghim model `model` trên profile mặc định.
fn config_with_role_model(role: &str, model: &str) -> Config {
    let mut config = config_with_role(role);
    // Role dùng profile "default" (= `[llm]` gốc); model chuyên trách phải nằm
    // trong allowed_models của profile đó.
    config.llm.allowed_models = vec!["claude-sonnet-5".to_string(), model.to_string()];
    config.roles[0].model = Some(model.to_string());
    config
}

async fn submit_and_wait(router: &Router, text: &str) -> RunId {
    router
        .submit(Incoming::new("cli", "local", "cli:local", text))
        .await
        .unwrap()
}

async fn tool_results(store: &MemoryStore) -> String {
    let parent_session = store
        .find_active_session("cli", "local")
        .await
        .unwrap()
        .expect("phải có session của Manager");
    let history = store.history(parent_session, None, 0).await.unwrap();
    history
        .iter()
        .filter(|message| message.role == Role::Tool)
        .filter_map(|message| message.text.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

/// (D37.4) Agent con được spawn với role ghim model phải chạy trên provider do
/// factory dựng cho model đó — KHÔNG phải provider của Manager.
#[tokio::test]
async fn subagent_uses_role_specific_model() {
    let store = Arc::new(MemoryStore::new());
    let provider = Arc::new(FakeProvider::new(vec![
        // (1) Manager spawn agent con role `qa`.
        LlmResponse::with_tool_calls(vec![spawn_call("s1", "qa", "việc cần model riêng")]),
        // (2) Manager trả lời xong — agent con đã chạy xong bên trong tool call.
        LlmResponse::text_only("Manager: đã nhận báo cáo"),
    ]));
    let factory_state = Arc::new(RecordingFactory {
        models: Mutex::new(Vec::new()),
        script: vec![LlmResponse::text_only("báo cáo từ model chuyên trách")],
    });
    let (_temp, router) = router_with_factory(
        store.clone(),
        provider,
        config_with_role_model("qa", "m-role"),
        Some(factory_state.factory()),
    )
    .await;

    let mut events = router.events();
    let run = submit_and_wait(&router, "giao việc cho qa").await;
    wait_final(&mut events, &run).await;

    let results = tool_results(&store).await;
    assert!(
        results.contains("báo cáo từ model chuyên trách"),
        "agent con phải chạy trên provider chuyên trách của role: {results}"
    );
    assert_eq!(
        factory_state.models(),
        vec!["m-role".to_string()],
        "factory phải được gọi đúng một lần với model của role"
    );
}

/// (D37.5) Hai agent con CÙNG role (hai lượt chạy riêng, tuần tự) dùng chung MỘT
/// provider từ cache (profile, model) — factory chỉ bị gọi một lần.
#[tokio::test]
async fn role_provider_is_cached_per_profile_and_model() {
    let store = Arc::new(MemoryStore::new());
    let provider = Arc::new(FakeProvider::new(vec![
        // Lượt 1: spawn → final.
        LlmResponse::with_tool_calls(vec![spawn_call("s1", "qa", "việc A")]),
        LlmResponse::text_only("Manager: xong lượt 1"),
        // Lượt 2: spawn → final.
        LlmResponse::with_tool_calls(vec![spawn_call("s2", "qa", "việc B")]),
        LlmResponse::text_only("Manager: xong lượt 2"),
    ]));
    // Script 2 response vì provider được cache — cả hai agent con dùng chung nó.
    let factory_state = Arc::new(RecordingFactory {
        models: Mutex::new(Vec::new()),
        script: vec![
            LlmResponse::text_only("báo cáo A"),
            LlmResponse::text_only("báo cáo B"),
        ],
    });
    let (_temp, router) = router_with_factory(
        store.clone(),
        provider,
        config_with_role_model("qa", "m-role"),
        Some(factory_state.factory()),
    )
    .await;

    let mut events = router.events();
    for lan in ["lượt 1", "lượt 2"] {
        let run = submit_and_wait(&router, lan).await;
        wait_final(&mut events, &run).await;
    }

    let results = tool_results(&store).await;
    assert!(results.contains("báo cáo A"), "{results}");
    assert!(results.contains("báo cáo B"), "{results}");
    assert_eq!(
        factory_state.models(),
        vec!["m-role".to_string()],
        "lượt 2 phải dùng provider từ cache, không dựng lại"
    );
}

/// (D37.2) Factory lỗi ⇒ agent con rơi về provider của Manager, run KHÔNG vỡ —
/// dự phòng không được phép chặn công việc.
#[tokio::test]
async fn role_provider_build_failure_falls_back_to_manager() {
    let store = Arc::new(MemoryStore::new());
    let provider = Arc::new(FakeProvider::new(vec![
        // (1) Manager spawn agent con.
        LlmResponse::with_tool_calls(vec![spawn_call("s1", "qa", "việc gì đó")]),
        // (2) Agent con dùng provider toàn cục (fallback).
        LlmResponse::text_only("báo cáo từ provider toàn cục"),
        // (3) Manager trả lời.
        LlmResponse::text_only("Manager: đã nhận"),
    ]));
    let factory_state = Arc::new(RecordingFactory {
        models: Mutex::new(Vec::new()),
        script: Vec::new(), // rỗng = factory trả lỗi ngay, không ghi model
    });
    let (_temp, router) = router_with_factory(
        store.clone(),
        provider,
        config_with_role_model("qa", "m-role"),
        Some(factory_state.factory()),
    )
    .await;

    let mut events = router.events();
    let run = submit_and_wait(&router, "giao việc").await;
    wait_final(&mut events, &run).await;

    let results = tool_results(&store).await;
    assert!(
        results.contains("báo cáo từ provider toàn cục"),
        "factory lỗi thì agent con phải dùng provider của Manager: {results}"
    );
    assert!(
        factory_state.models().is_empty(),
        "factory lỗi không được ghi model"
    );
}

/// (D37.1 + D37.4) RBAC bật: run của user role `qa` (ghim model) dùng provider chuyên
/// trách cho CHÍNH run Manager — text cuối là của provider do factory dựng.
#[tokio::test]
async fn manager_run_with_rbac_role_uses_role_model_provider() {
    let store = Arc::new(MemoryStore::new());
    // Provider toàn cục có script "sai" — nếu run vẫn dùng nó, test thất bại vì
    // text cuối không khớp.
    let provider = Arc::new(FakeProvider::new(vec![LlmResponse::text_only(
        "TỪ-PROVIDER-TOÀN-CỤC",
    )]));
    let factory_state = Arc::new(RecordingFactory {
        models: Mutex::new(Vec::new()),
        script: vec![LlmResponse::text_only("TỪ-MODEL-CHUYÊN-TRÁCH")],
    });

    let mut config = config_with_role_model("qa", "m-role");
    // RBAC bật: cli:local → qa.
    config.agent.user_roles = [("cli:local".to_string(), "qa".to_string())]
        .into_iter()
        .collect();
    let (_temp, router) = router_with_factory(
        store.clone(),
        provider,
        config,
        Some(factory_state.factory()),
    )
    .await;

    let mut events = router.events();
    let run = submit_and_wait(&router, "xin chào").await;
    let final_text = wait_final(&mut events, &run).await;

    assert_eq!(
        final_text, "TỪ-MODEL-CHUYÊN-TRÁCH",
        "run của role ghim model phải dùng provider chuyên trách"
    );
    assert_eq!(factory_state.models(), vec!["m-role".to_string()]);

    // (D37.7) Usage phải ghi vào sổ của model chuyên trách, KHÔNG phải model toàn
    // cục — nếu không, ngân sách theo model và /api/usage chỉ sai model.
    let day = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let by_role_model = store.usage_by_model(&day, "m-role").await.unwrap();
    assert!(
        by_role_model.total() > 0,
        "usage của run role phải ghi vào model chuyên trách `m-role`"
    );
    let by_global_model = store.usage_by_model(&day, "claude-sonnet-5").await.unwrap();
    assert_eq!(
        by_global_model.total(),
        0,
        "run của role ghim model không được ghi vào model toàn cục"
    );
}
