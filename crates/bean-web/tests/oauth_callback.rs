//! Black-box tests cho trang callback OAuth `GET /callback` (M49.1).
//!
//! # Trọng tâm
//!
//! * Trang **không cần đăng nhập** — redirect từ nền tảng không mang cookie Bean.
//! * Có `code` + `state` khớp phiên chờ (qua `oauth/start` thật) ⇒ 200 kèm URL
//!   cần dán, **không tự đổi token** (ghi secret vẫn phải qua `complete`).
//! * `state` lạ ⇒ trang báo phiên hết hạn thay vì 400/SPA.
//! * `error=...` từ nền tảng ⇒ hiển thị lỗi đã escape; mọi giá trị query là đầu
//!   vào không tin cậy — không HTML injection được vào trang.
//! * `/api/*` không tồn tại vẫn 404 JSON — route mới không phá ranh giới 22.17.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::Arc;

use axum::Router as AxumRouter;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use bean_core::{Router, RouterDeps};
use bean_llm::FakeProvider;
use bean_memory::{MemoryStore, Store};
use bean_security::CapWorkspace;
use bean_skills::SkillCatalog;
use bean_tools::ToolRegistry;
use bean_types::{Config, LlmResponse};
use bean_web::{
    AuthService, NoopRebind, NoopRestart, WebState, WebStateDeps, build_router, set_password,
};
use http_body_util::BodyExt;
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const ORIGIN: &str = "http://127.0.0.1:7878";
const HOST: &str = "127.0.0.1:7878";
/// Callback URI đăng ký ở developer portal TikTok — đúng kịch bản thật của
/// blackbean.io.vn: nền tảng redirect trình duyệt về đây sau khi ủy quyền.
const REDIRECT_URI: &str = "https://blackbean.io.vn/callback";

fn config_for(data: &Path, workspace: &Path) -> Config {
    let mut config = Config::default();
    config.data.dir = data.to_path_buf();
    config.agent.workspace = workspace.to_path_buf();
    config.web.public_origin = ORIGIN.to_string();
    config.web.session_ttl_hours = 1;
    config.validate().unwrap();
    config
}

fn sandbox_mode_cell() -> Arc<tokio::sync::watch::Sender<bean_types::config::SandboxMode>> {
    let (tx, _rx) = tokio::sync::watch::channel(bean_types::config::SandboxMode::Docker);
    Arc::new(tx)
}

fn build(config: Config) -> (tempfile::TempDir, AxumRouter) {
    set_password(&config.data.dir, PASSWORD, None).unwrap();
    let store: Arc<dyn Store> = Arc::new(MemoryStore::new());
    let workspace = Arc::new(CapWorkspace::open(config.agent.workspace.clone()).unwrap());
    let registry = ToolRegistry::with_workspace(workspace.clone());
    let draft_dir = config.agent.workspace.join("skills/_drafts");
    let skills = SkillCatalog::load_with_paths(&[], draft_dir.clone(), draft_dir);
    // Router cần kho secret để oauth/start đọc slot Client ID/Secret.
    let secrets = Arc::new(bean_settings::SecretStore::new(
        config.data.dir.join("secrets.env"),
    ));
    let router = Arc::new(Router::with_options(
        RouterDeps {
            config_path: None,
            default_profile: config.llm.as_profile(),
            config: config.clone(),
            store: store.clone(),
            registry: Arc::new(registry),
            llm: Arc::new(FakeProvider::new(Vec::<LlmResponse>::new())),
            audit: None,
            skills_index: skills.index(),
            skills: Some(skills.clone()),
            llm_state_path: None,
            speech: None,
            checkpoints: None,
        },
        bean_core::RouterOptions {
            secrets: Some(secrets),
            ..bean_core::RouterOptions::default()
        },
    ));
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

async fn fixture() -> (tempfile::TempDir, AxumRouter, String) {
    let dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir_in(dir.path()).unwrap();
    let config = config_for(&dir.path().join("data"), workspace.path());
    let (data_dir, app) = build(config);
    std::mem::forget(data_dir); // giữ data dir (auth.toml) sống cùng app
    let token = login(&app).await;
    (dir, app, token)
}

async fn login(app: &AxumRouter) -> String {
    let request = Request::builder()
        .method("POST")
        .uri("/api/auth/login")
        .header(header::HOST, HOST)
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

async fn post_json(app: &AxumRouter, token: &str, path: &str, body: &str) -> (StatusCode, String) {
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::HOST, HOST)
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("bean_session={token}"))
        .body(Body::from(body.to_owned()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

/// `GET /callback` như một redirect thật của nền tảng: KHÔNG cookie (trình
/// duyệt của TikTok redirect không mang phiên Bean), Host là domain thật.
async fn get_callback(app: &AxumRouter, host: &str, query: &str) -> (StatusCode, String) {
    let request = Request::builder()
        .method("GET")
        .uri(format!("/callback{query}"))
        .header(header::HOST, host)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(content_type.starts_with("text/html"), "{content_type}");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn query_value_of<'a>(authorize_url: &'a str, key: &str) -> Option<&'a str> {
    authorize_url.split_once('?').and_then(|(_, query)| {
        query.split('&').find_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            (name == key).then_some(value)
        })
    })
}

/// Lưu ý: `query_value_of` không giải mã percent-encoding — state sinh ra là
/// hex/base64 an toàn URL, khớp khi so trong test.
#[tokio::test]
async fn callback_without_query_is_info_page() {
    let (_dir, app, _token) = fixture().await;
    let (status, body) = get_callback(&app, "blackbean.io.vn", "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("đường callback OAuth của Bean"), "{body}");
}

#[tokio::test]
async fn callback_with_unknown_state_reports_expired_session() {
    let (_dir, app, _token) = fixture().await;
    let (status, body) =
        get_callback(&app, "blackbean.io.vn", "?code=abc&state=khong-ton-tai").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Không còn phiên chờ khớp"), "{body}");
}

#[tokio::test]
async fn callback_shows_paste_url_for_pending_session() {
    let (_dir, app, token) = fixture().await;
    // Tạo tài khoản tiktok kèm Client ID/Secret (step-up mật khẩu) — giống
    // kịch bản thật trên UI Marketing.
    let (status, body) = post_json(
        &app,
        &token,
        "/api/social/accounts",
        &format!(
            r#"{{"platform":"tiktok","label":"TikTok","handle":"@blackbean1909","client_id":"sb-client-key","client_secret":"sb-client-secret","password":"{PASSWORD}"}}"#
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let account_id = serde_json::from_str::<serde_json::Value>(&body)
        .unwrap()
        .pointer("/account/id")
        .and_then(serde_json::Value::as_i64)
        .expect("account id trong response");

    let (status, body) = post_json(
        &app,
        &token,
        "/api/social/oauth/start",
        &format!(r#"{{"account_id":{account_id},"redirect_uri":"{REDIRECT_URI}"}}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let authorize_url = serde_json::from_str::<serde_json::Value>(&body)
        .unwrap()
        .pointer("/authorize_url")
        .and_then(serde_json::Value::as_str)
        .expect("authorize_url trong response")
        .to_string();
    let state = query_value_of(&authorize_url, "state").expect("state trong authorize_url");

    // Redirect từ TikTok: không cookie, Host là domain thật, query có code+state.
    let (status, page) = get_callback(
        &app,
        "blackbean.io.vn",
        &format!("?code=auth-code-1&state={state}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("Đã nhận mã ủy quyền"), "{page}");
    assert!(
        page.contains("https://blackbean.io.vn/callback?code=auth-code-1"),
        "{page}"
    );
    // Quan trọng: trang KHÔNG tự đổi token — phiên chờ vẫn còn cho complete.
    let (_, page_again) = get_callback(
        &app,
        "blackbean.io.vn",
        &format!("?code=auth-code-1&state={state}"),
    )
    .await;
    assert!(
        page_again.contains("Đã nhận mã ủy quyền"),
        "peek không được tiêu thụ phiên"
    );
}

#[tokio::test]
async fn callback_escapes_platform_error_and_query_values() {
    let (_dir, app, _token) = fixture().await;
    // error từ nền tảng — hiển thị nguyên văn (đã escape) thay vì 400.
    let (status, body) = get_callback(
        &app,
        "blackbean.io.vn",
        "?error=access_denied&error_description=ng%C6%B0%E1%BB%9Di%20d%C3%B9ng%20t%E1%BB%AB%20ch%E1%BB%91i&state=s1",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Ủy quyền không thành công"), "{body}");
    assert!(body.contains("access_denied"), "{body}");
    assert!(body.contains("người dùng từ chối"), "{body}");

    // Giá trị query chứa HTML — phải bị escape, không chèn thẻ vào trang.
    let (status, body) = get_callback(
        &app,
        "blackbean.io.vn",
        "?code=%3Cscript%3Ealert(1)%3C%2Fscript%3E&state=%3Cb%3E",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("<script>alert"), "{body}");
    assert!(!body.contains("<b>"), "{body}");
}

/// Route mới không được phá ranh giới mục 22.17: `/api/*` lạ vẫn 404 JSON.
#[tokio::test]
async fn api_not_found_stays_json_not_spa() {
    let (_dir, app, token) = fixture().await;
    let request = Request::builder()
        .method("GET")
        .uri("/api/khong-ton-tai")
        .header(header::HOST, HOST)
        .header(header::COOKIE, format!("bean_session={token}"))
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = String::from_utf8_lossy(&bytes);
    assert!(body.trim_start().starts_with('{'), "{body}");
}

/// Sơ đồ scheme: host domain thật ⇒ https, localhost/IP ⇒ http — khớp callback
/// đăng ký ở developer portal.
#[tokio::test]
async fn callback_scheme_matches_host_kind() {
    let (_dir, app, _token) = fixture().await;
    let (_, domain) = get_callback(&app, "blackbean.io.vn", "?code=x&state=y").await;
    assert!(
        domain.contains("https://blackbean.io.vn/callback?code=x"),
        "{domain}"
    );
    let (_, local) = get_callback(&app, "127.0.0.1:7878", "?code=x&state=y").await;
    assert!(
        local.contains("http://127.0.0.1:7878/callback?code=x"),
        "{local}"
    );
}
