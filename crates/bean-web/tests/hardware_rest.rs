//! Black-box tests cho REST giám sát phần cứng (M39): `GET /api/hardware`,
//! `GET /api/hardware/history`, `GET /api/hardware/alerts`.
//!
//! # Trọng tâm (mục 6 của đặc tả M39)
//!
//! * 401 khi chưa đăng nhập — đứng sau cùng hàng rào cookie với mọi `/api`;
//! * `[hardware]` tắt (không có `HardwareShared` trong state) ⇒ **404 JSON**
//!   `module_disabled`, không rơi vào SPA fallback;
//! * RBAC bật, role không có tag `hardware-read` ⇒ **403** `hardware_read_required`;
//! * metric lạ trên `history` ⇒ **422**, parse trước khi chạm DB;
//! * admin (`tool_tags = ["*"]`) đọc được snapshot kèm `firing` và
//!   `sample_interval_seconds` cho refetchInterval của UI.
//!
//! Đường 200 của history/alerts chạm PostgreSQL thật — đã có test riêng trong
//! `bean-hardware` (tự skip khi thiếu PG); ở đây dùng pool **lười trỏ cổng chết**
//! vì các nhánh được test không bao giờ acquire kết nối.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::Router as AxumRouter;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use bean_core::{Router, RouterDeps};
use bean_hardware::{FiringKeys, HardwareHandle, HardwareShared};
use bean_llm::FakeProvider;
use bean_memory::{MemoryStore, Store};
use bean_security::CapWorkspace;
use bean_skills::SkillCatalog;
use bean_tools::ToolRegistry;
use bean_types::config::RoleConfig;
use bean_types::{ADMIN_ROLE, Config, LlmResponse};
use bean_web::{
    AuthService, NoopRebind, ProcessRestart, WebState, WebStateDeps, build_router, set_password,
};
use http_body_util::BodyExt;
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const ORIGIN: &str = "http://127.0.0.1:7878";

struct NoRestart;

impl ProcessRestart for NoRestart {
    fn request(&self) -> bool {
        false
    }
}

fn sandbox_mode_cell() -> Arc<tokio::sync::watch::Sender<bean_types::config::SandboxMode>> {
    let (tx, _rx) = tokio::sync::watch::channel(bean_types::config::SandboxMode::Docker);
    Arc::new(tx)
}

fn role(name: &str, tags: &[&str]) -> RoleConfig {
    RoleConfig {
        name: name.to_string(),
        tool_tags: tags.iter().map(|tag| (*tag).to_string()).collect(),
        forbid_tags: Vec::new(),
        allowed_tool_tags: Vec::new(),
        context_budget_tokens: None,
        daily_token_budget: None,
        provider: None,
        model: None,
    }
}

/// `viewer`: `(user, role)` — `Some` ⇒ RBAC bật (chỉ khi `user_roles` có phần tử).
fn config_for(data: &Path, workspace: &Path, viewer: Option<(&str, &str)>) -> Config {
    let mut config = Config::default();
    config.data.dir = data.to_path_buf();
    config.agent.workspace = workspace.to_path_buf();
    config.web.public_origin = ORIGIN.to_string();
    config.web.session_ttl_hours = 1;
    config.roles = vec![role(ADMIN_ROLE, &["*"]), role("developer", &["dev-write"])];
    if let Some((user, role_name)) = viewer {
        config
            .agent
            .user_roles
            .insert(user.to_string(), role_name.to_string());
        config.agent.allowed_users = vec![user.to_string()];
        config.web.user_id = user.to_string();
    }
    config.hardware.enabled = true;
    config.validate().unwrap();
    config
}

/// `HardwareShared` dựng tay — pool lười trỏ cổng chết (1 cổng chắc chắn đóng)
/// giống helper `fresh_pool` của `bean-hardware`: nhánh được test không chạm DB,
/// còn nếu chạm nhầm thì acquire_timeout 200ms làm test lỗi nhanh, không treo.
fn hardware_shared_with_firing(firing: &[&str]) -> HardwareShared {
    let snapshot: HardwareHandle = Arc::new(RwLock::new(Some(
        bean_hardware::types::HwSnapshot::all_unavailable(
            "2026-12-16T00:00:00Z".to_string(),
            "không có mẫu đo trong test",
        ),
    )));
    let firing_keys: FiringKeys = Arc::new(RwLock::new(
        firing.iter().map(|key| (*key).to_string()).collect(),
    ));
    let pool = {
        use sqlx::postgres::PgConnectOptions;
        let options = PgConnectOptions::new()
            .host("127.0.0.1")
            .port(1)
            .username("bean")
            .database("khong_co");
        sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_millis(200))
            .connect_lazy_with(options)
    };
    HardwareShared {
        snapshot,
        firing: firing_keys,
        store_pool: pool,
    }
}

fn build(config: Config, hardware: Option<HardwareShared>) -> (tempfile::TempDir, AxumRouter) {
    std::fs::create_dir_all(&config.data.dir).unwrap();
    std::fs::create_dir_all(&config.agent.workspace).unwrap();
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
        llm: Arc::new(FakeProvider::new(Vec::<LlmResponse>::new())),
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
        restart: Arc::new(NoRestart),
        os_auth: Arc::new(bean_security::FakeOsAuth::default()),
        sandbox_mode: sandbox_mode_cell(),
    })
    .unwrap()
    .with_hardware(hardware);
    (tempfile::tempdir().unwrap(), build_router(state))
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

async fn get_json(
    app: &AxumRouter,
    uri: &str,
    cookie: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder()
        .method("GET")
        .uri(uri)
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, ORIGIN);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, format!("bean_session={cookie}"));
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let payload = response.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&payload).unwrap_or(serde_json::Value::Null);
    (status, json)
}

#[tokio::test]
async fn without_session_is_unauthorized() {
    let dir = tempfile::tempdir().unwrap();
    let config = config_for(
        &dir.path().join("data"),
        &dir.path().join("workspace"),
        None,
    );
    let (_keep, app) = build(config, Some(hardware_shared_with_firing(&[])));
    let (status, _) = get_json(&app, "/api/hardware", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn module_off_is_not_found_json_on_all_routes() {
    let dir = tempfile::tempdir().unwrap();
    let config = config_for(
        &dir.path().join("data"),
        &dir.path().join("workspace"),
        None,
    );
    // Không `with_hardware` — đúng hình dạng `serve.rs` khi `[hardware].enabled = false`.
    let (_keep, app) = build(config, None);
    let cookie = login(&app).await;

    for uri in [
        "/api/hardware",
        "/api/hardware/history?metric=cpu_load&minutes=15",
        "/api/hardware/alerts",
    ] {
        let (status, payload) = get_json(&app, uri, Some(&cookie)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "route {uri}");
        assert_eq!(payload["code"], "module_disabled", "route {uri}");
    }
}

#[tokio::test]
async fn role_without_hardware_tag_is_forbidden() {
    let dir = tempfile::tempdir().unwrap();
    // RBAC bật: viewer là `developer` — chỉ có `dev-write`, không có `hardware-read`.
    let config = config_for(
        &dir.path().join("data"),
        &dir.path().join("workspace"),
        Some(("web:qa", "developer")),
    );
    let (_keep, app) = build(config, Some(hardware_shared_with_firing(&[])));
    let cookie = login(&app).await;

    for uri in ["/api/hardware", "/api/hardware/alerts"] {
        let (status, payload) = get_json(&app, uri, Some(&cookie)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "route {uri}");
        assert_eq!(payload["code"], "hardware_read_required", "route {uri}");
    }
}

#[tokio::test]
async fn unknown_metric_is_unprocessable() {
    let dir = tempfile::tempdir().unwrap();
    let config = config_for(
        &dir.path().join("data"),
        &dir.path().join("workspace"),
        None,
    );
    let (_keep, app) = build(config, Some(hardware_shared_with_firing(&[])));
    let cookie = login(&app).await;

    let (status, payload) = get_json(
        &app,
        "/api/hardware/history?metric=fan_speed&minutes=15",
        Some(&cookie),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(payload["code"], "unknown_metric");
}

#[tokio::test]
async fn admin_reads_snapshot_with_firing_and_interval() {
    let dir = tempfile::tempdir().unwrap();
    let config = config_for(
        &dir.path().join("data"),
        &dir.path().join("workspace"),
        Some(("web:admin", ADMIN_ROLE)),
    );
    let (_keep, app) = build(
        config,
        Some(hardware_shared_with_firing(&["ram_used_pct::gt"])),
    );
    let cookie = login(&app).await;

    let (status, payload) = get_json(&app, "/api/hardware", Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    // Snapshot chưa kịp sampler tick thật nhưng fixture "all unavailable" trung thực:
    // các nhóm `available: false` kèm lý do — không số 0 giả (K26).
    assert_eq!(payload["snapshot"]["cpu"]["available"], false);
    assert!(payload["snapshot"]["cpu"]["reason"].is_string());
    // Huy hiệu firing đi thẳng từ shared sang REST.
    assert_eq!(payload["firing"], serde_json::json!(["ram_used_pct::gt"]));
    // UI dùng trường này làm refetchInterval.
    assert_eq!(payload["sample_interval_seconds"], 30);
}
