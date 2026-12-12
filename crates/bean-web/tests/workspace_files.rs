//! Black-box tests cho editor workspace: `GET/PUT /api/workspace/file`,
//! `GET /api/workspace/files`.
//!
//! # Trọng tâm
//!
//! Editor là cửa đọc/ghi file mới trên web, nên mỗi test khẳng định một ranh
//! giới: path jail chặn `..`/tuyệt đối, file nhị phân bị từ chối, file lớn bị
//! cắt kèm cờ, trần nội dung ghi, 401 khi chưa đăng nhập, và **mỗi lần ghi phải
//! còn trong audit** (không bao giờ chứa nội dung file).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::Arc;

use axum::Router as AxumRouter;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use bean_core::{Router, RouterDeps};
use bean_llm::FakeProvider;
use bean_memory::{MemoryStore, Store};
use bean_security::{AuditLog, CapWorkspace};
use bean_skills::SkillCatalog;
use bean_tools::ToolRegistry;
use bean_types::Config;
use bean_web::{
    AuthService, NoopRebind, NoopRestart, WebState, WebStateDeps, build_router, set_password,
};
use http_body_util::BodyExt;
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const ORIGIN: &str = "http://127.0.0.1:7878";

fn config_for(data: &Path, workspace: &Path) -> Config {
    let mut config = Config::default();
    config.data.dir = data.to_path_buf();
    config.agent.workspace = workspace.to_path_buf();
    config.web.public_origin = ORIGIN.to_string();
    config.web.session_ttl_hours = 1;
    config.validate().unwrap();
    config
}

/// Dựng app web với audit bật (kiểm tra `workspace.write`) — registry rỗng vì
/// các test này không đụng tool của agent, chỉ REST editor.
fn build(config: Config, audit: Option<Arc<AuditLog>>) -> (tempfile::TempDir, AxumRouter) {
    set_password(&config.data.dir, PASSWORD, None).unwrap();
    let store: Arc<dyn Store> = Arc::new(MemoryStore::new());
    let workspace = Arc::new(CapWorkspace::open(config.agent.workspace.clone()).unwrap());
    let registry = ToolRegistry::with_workspace(workspace.clone());
    let draft_dir = config.agent.workspace.join("skills/_drafts");
    let skills = SkillCatalog::load_with_paths(&[], draft_dir.clone(), draft_dir);
    let router = Arc::new(Router::new(RouterDeps {
        config_path: None,
        default_profile: config.llm.as_profile(),
        config: config.clone(),
        store: store.clone(),
        registry: Arc::new(registry),
        llm: Arc::new(FakeProvider::new(Vec::<bean_types::LlmResponse>::new())),
        audit: None,
        skills_index: skills.index(),
        skills: Some(skills.clone()),
        llm_state_path: None,
        speech: None,

        checkpoints: None,
    }));
    let auth = AuthService::load(&config, Arc::clone(&store)).unwrap();
    let state = WebState::new(WebStateDeps {
        config,
        store,
        router,
        auth,
        audit,
        skills,
        workspace: Some(workspace),
        speech: None,
        rebind: Arc::new(NoopRebind),
        restart: Arc::new(NoopRestart),
        os_auth: Arc::new(bean_security::FakeOsAuth::default()),
        sandbox_mode: sandbox_mode_cell(),
    })
    .unwrap();
    (tempfile::tempdir().unwrap(), build_router(state))
}

fn sandbox_mode_cell() -> Arc<tokio::sync::watch::Sender<bean_types::config::SandboxMode>> {
    let (tx, _rx) = tokio::sync::watch::channel(bean_types::config::SandboxMode::Docker);
    Arc::new(tx)
}

/// Fixture chuẩn: workspace đã có vài file + cây `.git/` phải bị ẩn.
struct Fixture {
    _dir: tempfile::TempDir,
    workspace: tempfile::TempDir,
    app: AxumRouter,
    token: String,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // TempDir tự dọn theo thứ tự field drop — giữ workspace sống đến đây.
    }
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir_in(dir.path()).unwrap();
    let config = config_for(&dir.path().join("data"), workspace.path());
    let (app_dir, app) = build(config, None);
    std::mem::forget(app_dir); // giữ data dir sống cùng workspace
    let token = login(&app).await;
    Fixture {
        _dir: dir,
        workspace,
        app,
        token,
    }
}

async fn login(app: &AxumRouter) -> String {
    let request = Request::builder()
        .method("POST")
        .uri("/api/auth/login")
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|value| value.to_str().ok())
        .unwrap();
    cookie
        .split(';')
        .next()
        .and_then(|value| value.split_once('=').map(|(_, token)| token))
        .unwrap()
        .to_string()
}

async fn get(app: &AxumRouter, token: &str, uri: &str) -> (StatusCode, serde_json::Value) {
    let request = Request::builder()
        .method("GET")
        .uri(uri)
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, ORIGIN)
        .header(header::COOKIE, format!("bean_session={token}"))
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn put(app: &AxumRouter, token: Option<&str>, body: &str) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder()
        .method("PUT")
        .uri("/api/workspace/file")
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = token {
        builder = builder.header(header::COOKIE, format!("bean_session={token}"));
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn seed_workspace(root: &Path) {
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join(".git/objects")).unwrap();
    std::fs::write(root.join("README.md"), "# Workspace\n").unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(root.join(".git/config"), "[core]\n").unwrap();
}

#[tokio::test]
async fn files_list_returns_paths_and_hides_git_dir() {
    let fx = fixture().await;
    seed_workspace(fx.workspace.path());
    let (status, json) = get(&fx.app, &fx.token, "/api/workspace/files").await;
    assert_eq!(status, StatusCode::OK);
    let files = json["files"].as_array().unwrap();
    let names: Vec<&str> = files.iter().filter_map(|value| value.as_str()).collect();
    assert!(names.contains(&"README.md"));
    assert!(names.contains(&"src/main.rs"));
    assert!(!names.iter().any(|name| name.starts_with(".git/")));
    assert_eq!(json["truncated"], false);
}

#[tokio::test]
async fn read_file_returns_content_and_size() {
    let fx = fixture().await;
    seed_workspace(fx.workspace.path());
    let (status, json) = get(&fx.app, &fx.token, "/api/workspace/file?path=src/main.rs").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["path"], "src/main.rs");
    assert_eq!(json["content"], "fn main() {}\n");
    assert_eq!(json["truncated"], false);
    assert!(json["size"].as_u64().unwrap() >= 13);
}

#[tokio::test]
async fn read_rejects_path_escape_with_403() {
    let fx = fixture().await;
    // File nằm NGOÀI workspace (thư mục anh em) — mọi cách tiếp đều phải chặn.
    let outside = fx.workspace.path().parent().unwrap().join("outside.txt");
    std::fs::write(&outside, "secret").unwrap();
    for path in ["../outside.txt", "/etc/passwd", "..%2Foutside.txt"] {
        let uri = format!("/api/workspace/file?path={path}");
        let (status, json) = get(&fx.app, &fx.token, &uri).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "path `{path}` phải bị jail");
        assert_eq!(json["code"], "not_in_workspace");
    }
}

#[tokio::test]
async fn read_binary_file_rejected_422() {
    let fx = fixture().await;
    std::fs::write(fx.workspace.path().join("blob.bin"), [0u8, 1, 2, 3]).unwrap();
    let (status, json) = get(&fx.app, &fx.token, "/api/workspace/file?path=blob.bin").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(json["code"], "binary_file");
}

#[tokio::test]
async fn read_large_file_is_truncated() {
    let fx = fixture().await;
    // Trần đọc của editor là 1_000_000 byte (rest_workspace::MAX_READ_BYTES).
    let big = "a".repeat(1_000_500);
    std::fs::write(fx.workspace.path().join("big.txt"), &big).unwrap();
    let (status, json) = get(&fx.app, &fx.token, "/api/workspace/file?path=big.txt").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["truncated"], true);
    assert_eq!(json["content"].as_str().unwrap().len(), 1_000_000);
}

#[tokio::test]
async fn write_creates_parents_and_audits_without_content() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir_in(dir.path()).unwrap();
    let data = dir.path().join("data");
    let config = config_for(&data, workspace.path());
    let audit = AuditLog::open(&data.join("audit")).unwrap();
    let (_keep, app) = build(config, Some(Arc::new(audit)));
    let token = login(&app).await;

    let body = r##"{"path":"notes/deep/todo.md","content":"# Việc cần làm\n"}"##;
    let (status, json) = put(&app, Some(&token), body).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["path"], "notes/deep/todo.md");
    let written = std::fs::read_to_string(workspace.path().join("notes/deep/todo.md")).unwrap();
    assert_eq!(written, "# Việc cần làm\n");
    assert_eq!(json["size"], written.len() as u64);

    // Audit phải ghi event `workspace.write` với decided_by, nhưng KHÔNG chứa
    // nội dung file — nội dung có thể là secret người dùng dán vào editor.
    let audit = AuditLog::open(&data.join("audit")).unwrap();
    let entries = audit.read_recent(None, 100);
    let raw = serde_json::to_string(&entries).unwrap();
    assert!(raw.contains("workspace.write"));
    assert!(raw.contains("notes/deep/todo.md"));
    assert!(!raw.contains("Việc cần làm"));
}

#[tokio::test]
async fn write_rejects_escape_and_too_large_content() {
    let fx = fixture().await;
    // Path jail trên PUT.
    let (status, json) = put(
        &fx.app,
        Some(&fx.token),
        r#"{"path":"../evil.md","content":"x"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(json["code"], "not_in_workspace");
    // Trần nội dung ghi (512 KB) — vượt phải 422, không âm thầm cắt.
    let big = "x".repeat(512 * 1024 + 1);
    let body = format!(r#"{{"path":"big.md","content":"{big}"}}"#);
    let (status, json) = put(&fx.app, Some(&fx.token), &body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(json["code"], "content_too_large");
}

#[tokio::test]
async fn unauthenticated_requests_get_401() {
    let fx = fixture().await;
    let (status, _) = get(&fx.app, "invalid-token", "/api/workspace/files").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = put(&fx.app, None, r#"{"path":"a.md","content":"x"}"#).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
