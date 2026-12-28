//! Black-box tests cho nháp marketing trong workspace: `GET /api/social/drafts`
//! và `GET /api/social/drafts/:name`.
//!
//! # Trọng tâm
//!
//! Nháp là cửa đọc file mới trên web, nên mỗi test khẳng định một ranh giới:
//! lọc đúng `drafts/*.md`, thư mục chưa tồn tại = danh sách rỗng (không phải
//! lỗi), tên lạ (`..`, Unicode) bị chặn 404, file lớn bị cắt kèm cờ, và 401
//! khi chưa đăng nhập.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

use axum::Router as AxumRouter;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use bean_core::{Router, RouterDeps};
use bean_llm::FakeProvider;
use bean_memory::{MemoryStore, Store};
use bean_security::CapWorkspace;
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

/// Dựng app web với workspace thật (`CapWorkspace`) — registry rỗng vì các test
/// này không đụng tool của agent, chỉ REST đọc nháp.
fn build(config: Config) -> (tempfile::TempDir, AxumRouter) {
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
        audit: None,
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

use std::sync::Arc;

/// Fixture chuẩn: workspace tạm + app + token đăng nhập.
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
    let (app_dir, app) = build(config);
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

async fn get_as(
    app: &AxumRouter,
    token: Option<&str>,
    uri: &str,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder()
        .method("GET")
        .uri(uri)
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, ORIGIN);
    if let Some(token) = token {
        builder = builder.header(header::COOKIE, format!("bean_session={token}"));
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn drafts_list_filters_md_and_sorts_by_name() {
    let fx = fixture().await;
    let drafts = fx.workspace.path().join("drafts");
    std::fs::create_dir_all(drafts.join("sub")).unwrap();
    std::fs::write(drafts.join("bpost-marketing.md"), "# BPOST\n").unwrap();
    std::fs::write(drafts.join("announce.md"), "hello").unwrap();
    std::fs::write(drafts.join("notes.txt"), "không phải md").unwrap();
    std::fs::write(drafts.join("sub/nested.md"), "không quét đệ quy").unwrap();

    let (status, body) = get_as(&fx.app, Some(&fx.token), "/api/social/drafts").await;
    assert_eq!(status, StatusCode::OK);
    let drafts = body["drafts"].as_array().unwrap();
    let names: Vec<&str> = drafts
        .iter()
        .map(|draft| draft["name"].as_str().unwrap())
        .collect();
    // Chỉ file `.md` ở gốc `drafts/`, sort theo tên — file khác và thư mục con bị lọc.
    assert_eq!(names, vec!["announce", "bpost-marketing"]);
    assert_eq!(drafts[0]["size_bytes"].as_u64().unwrap(), 5); // "hello"
}

#[tokio::test]
async fn drafts_list_empty_when_dir_missing() {
    let fx = fixture().await;
    let (status, body) = get_as(&fx.app, Some(&fx.token), "/api/social/drafts").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["drafts"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn draft_content_returns_text() {
    let fx = fixture().await;
    let drafts = fx.workspace.path().join("drafts");
    std::fs::create_dir_all(&drafts).unwrap();
    std::fs::write(drafts.join("bpost.md"), "# BPOST\nnội dung nháp").unwrap();

    let (status, body) = get_as(&fx.app, Some(&fx.token), "/api/social/drafts/bpost").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["name"].as_str().unwrap(), "bpost");
    assert_eq!(body["content"].as_str().unwrap(), "# BPOST\nnội dung nháp");
    assert!(!body["truncated"].as_bool().unwrap());
}

#[tokio::test]
async fn draft_content_missing_returns_404() {
    let fx = fixture().await;
    let (status, _) = get_as(&fx.app, Some(&fx.token), "/api/social/drafts/khong-ton-tai").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn draft_content_rejects_bad_names() {
    let fx = fixture().await;
    // `..` (path traversal), `/`, Unicode, quá 80 byte — tất cả 404, không lộ
    // cấu trúc thư mục, không chạm file ngoài `drafts/`.
    for name in ["..%2Fsecrets.env", "a%2F..%2Fb", "nh%C3%A1p", "a?x=1"] {
        let (status, _) = get_as(
            &fx.app,
            Some(&fx.token),
            &format!("/api/social/drafts/{name}"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "tên `{name}` phải bị chặn");
    }
}

#[tokio::test]
async fn draft_content_truncates_large_file() {
    let fx = fixture().await;
    let drafts = fx.workspace.path().join("drafts");
    std::fs::create_dir_all(&drafts).unwrap();
    // Trần đọc là 64 KiB (`MAX_DRAFT_BYTES` trong rest_social_drafts) — ghi dư
    // 10 byte để chắc chắn vượt trần, cắt đúng ranh giới byte.
    let big = "a".repeat(64 * 1024 + 10);
    std::fs::write(drafts.join("big.md"), &big).unwrap();

    let (status, body) = get_as(&fx.app, Some(&fx.token), "/api/social/drafts/big").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["truncated"].as_bool().unwrap());
    assert_eq!(body["content"].as_str().unwrap().chars().count(), 64 * 1024);
}

#[tokio::test]
async fn drafts_require_login() {
    let fx = fixture().await;
    let (status, _) = get_as(&fx.app, None, "/api/social/drafts").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = get_as(&fx.app, None, "/api/social/drafts/announce").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
