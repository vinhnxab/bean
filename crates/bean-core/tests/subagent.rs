//! Test sub-agent (S3) — Manager spawn agent con qua Router, mọi kịch bản dùng
//! FakeProvider dựng sẵn (không mạng, không tốn tiền — agents.md mục 20).
//!
//! Thứ tự script của FakeProvider **xác định** vì agent con chạy đồng bộ bên trong
//! tool call của Manager: Manager gọi LLM (1) → tool `spawn_agent` → agent con gọi
//! LLM (2) → Manager gọi LLM (3).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::time::Duration;

use bean_core::Incoming;
use bean_core::router::{Router, RouterDeps, RouterOptions};
use bean_core::store::MemoryStore;
use bean_llm::{FakeProvider, LlmProvider};
use bean_memory::traits::*;
use bean_security::CapWorkspace;
use bean_tools::ToolRegistry;
use bean_types::config::RoleConfig;
use bean_types::{Config, LlmResponse, Role, RunEvent, RunId, ToolCall};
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
    let temp = tempfile::tempdir().unwrap();
    let workspace = Arc::new(CapWorkspace::open(temp.path().to_path_buf()).unwrap());
    let mut registry = ToolRegistry::with_workspace(workspace);
    // Tool duy nhất: spawn_agent (Safe) — đủ cho mọi kịch bản S3.
    registry
        .register(bean_tools::subagent::spawn_agent())
        .unwrap();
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
