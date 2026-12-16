//! Black-box tests cho CRUD role RBAC (M38): `/api/settings/roles`.
//!
//! # Trọng tâm bảo mật
//!
//! * Chưa đăng nhập → 401; RBAC bật + role thường → 403 cho mọi mutation.
//! * Mutation yêu cầu step-up mật khẩu (D19.5) — sai mật khẩu → 401/403.
//! * Tạo role trùng tên → 409; sửa role không tồn tại → 404.
//! * Xoá role đang được gán → 409 `role_in_use` (fail-closed).
//! * Guard chống tự-khoá: không xoá/sửa role `administrator` duy nhất.
//! * Ghi thành công ⇒ `restart_required = true` và file `bean.toml` chứa role mới.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router as AxumRouter;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use bean_core::{Router, RouterDeps, RouterOptions};
use bean_llm::FakeProvider;
use bean_memory::{MemoryStore, Store};
use bean_security::{CapWorkspace, FakeOsAuth};
use bean_skills::SkillCatalog;
use bean_tools::{ToolRegistry, builtin::files::tool::read_file};
use bean_types::config::RoleConfig;
use bean_types::{Config, LlmResponse};
use bean_web::{
    AuthService, NoopRebind, NoopRestart, WebState, WebStateDeps, build_router, set_password,
};
use http_body_util::BodyExt;
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const ORIGIN: &str = "http://127.0.0.1:7878";
const BEAN_TOML: &str = "[agent]\nworkspace = \"./workspace\"\n";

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

/// RBAC bật: `viewer` là `(user_id, role_name)`; `None` ⇒ RBAC tắt.
fn config_for(data: &Path, workspace: &Path, viewer: Option<(&str, &str)>) -> Config {
    let mut config = Config::default();
    config.data.dir = data.to_path_buf();
    config.agent.workspace = workspace.to_path_buf();
    config.web.public_origin = ORIGIN.to_string();
    config.web.session_ttl_hours = 1;
    config.llm.api_key_env = "BEAN_TEST_ROLES_KEY".to_string();
    if let Some((user, role_name)) = viewer {
        config
            .agent
            .user_roles
            .insert(user.to_string(), role_name.to_string());
        config.agent.allowed_users = vec![user.to_string()];
        config.web.user_id = user.to_string();
        config.roles = vec![role("administrator", &["*"]), role("dev", &["dev-read"])];
    }
    config.validate().unwrap();
    config
}

fn build(config: Config, config_toml: Option<&Path>) -> AxumRouter {
    set_password(&config.data.dir, PASSWORD, None).unwrap();
    let store: Arc<dyn Store> = Arc::new(MemoryStore::new());
    let workspace = Arc::new(CapWorkspace::open(config.agent.workspace.clone()).unwrap());
    let mut registry = ToolRegistry::with_workspace(workspace.clone());
    registry.register(read_file()).unwrap();
    let draft_dir = config.agent.workspace.join("skills/_drafts");
    let skills = SkillCatalog::load_with_paths(&[], draft_dir.clone(), draft_dir);
    let secret_store = Arc::new(bean_settings::SecretStore::new(
        config.data.dir.join("secrets.env"),
    ));
    let router = Arc::new(Router::with_options(
        RouterDeps {
            config_path: config_toml.map(Path::to_path_buf),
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
        RouterOptions {
            secrets: Some(secret_store),
            ..RouterOptions::default()
        },
    ));
    let auth = AuthService::load(&config, Arc::clone(&store)).unwrap();
    let (tx, rx) = tokio::sync::watch::channel(bean_types::config::SandboxMode::Docker);
    std::mem::forget(rx);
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
        os_auth: Arc::new(FakeOsAuth::default()),
        sandbox_mode: Arc::new(tx),
    })
    .unwrap();
    build_router(state)
}

fn fixture(viewer: Option<(&str, &str)>) -> (tempfile::TempDir, PathBuf, AxumRouter) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let workspace = dir.path().join("workspace");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&workspace).unwrap();
    let config_toml = dir.path().join("bean.toml");
    std::fs::write(&config_toml, BEAN_TOML).unwrap();
    let config = config_for(&data, &workspace, viewer);
    let app = build(config, Some(&config_toml));
    (dir, config_toml, app)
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

async fn request_json(
    app: &AxumRouter,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = token {
        builder = builder.header(header::COOKIE, format!("bean_session={token}"));
    }
    let response = app
        .clone()
        .oneshot(
            builder
                .body(Body::from(body.unwrap_or("{}").to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let json = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    (status, json)
}

fn code_of(json: &serde_json::Value) -> String {
    json.get("code")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

// ────────────────── /api/settings/roles ──────────────────

#[tokio::test]
async fn roles_requires_login() {
    let (_dir, _toml, app) = fixture(None);
    let (status, _) = request_json(&app, "GET", "/api/settings/roles", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = request_json(
        &app,
        "POST",
        "/api/settings/roles",
        None,
        Some(r#"{"name":"x","password":"y"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn roles_list_returns_disk_roles() {
    let (_dir, _toml, app) = fixture(Some(("web:admin", "administrator")));
    let token = login(&app).await;
    let (status, json) = request_json(&app, "GET", "/api/settings/roles", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        json.get("rbac_enabled"),
        Some(&serde_json::Value::Bool(true))
    );
    let roles = json
        .get("roles")
        .and_then(serde_json::Value::as_array)
        .unwrap();
    // Fixture ghi BEAN_TOML tối thiểu (không có [[roles]]) — đĩa rỗng ⇒ 0 role.
    // RAM có 2 role nhưng GET đọc đĩa (nguồn sự thật sau khi ghi).
    assert_eq!(roles.len(), 0);
}

#[tokio::test]
async fn roles_create_requires_admin_under_rbac() {
    let (_dir, _toml, app) = fixture(Some(("web:dev", "dev")));
    let token = login(&app).await;
    let body = format!(r#"{{"name":"qa","tool_tags":["dev-read"],"password":"{PASSWORD}"}}"#);
    let (status, json) = request_json(
        &app,
        "POST",
        "/api/settings/roles",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(code_of(&json), "admin_required");
}

#[tokio::test]
async fn roles_create_rejects_wrong_password() {
    let (_dir, _toml, app) = fixture(Some(("web:admin", "administrator")));
    let token = login(&app).await;
    let (status, _) = request_json(
        &app,
        "POST",
        "/api/settings/roles",
        Some(&token),
        Some(r#"{"name":"qa","tool_tags":["dev-read"],"password":"wrong"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn roles_create_and_update_roundtrip() {
    let (_dir, toml, app) = fixture(Some(("web:admin", "administrator")));
    let token = login(&app).await;
    // Tạo role mới.
    let body =
        format!(r#"{{"name":"qa","tool_tags":["dev-read","test-run"],"password":"{PASSWORD}"}}"#);
    let (status, json) = request_json(
        &app,
        "POST",
        "/api/settings/roles",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {json}");
    assert_eq!(
        json.get("restart_required"),
        Some(&serde_json::Value::Bool(true))
    );
    let roles = json
        .get("roles")
        .and_then(serde_json::Value::as_array)
        .unwrap();
    assert_eq!(roles.len(), 1);
    assert_eq!(
        roles[0].get("name").and_then(serde_json::Value::as_str),
        Some("qa")
    );
    // File trên đĩa phải chứa role mới.
    let disk = std::fs::read_to_string(&toml).unwrap();
    assert!(disk.contains("[[roles]]"), "đĩa phải có [[roles]]: {disk}");
    assert!(disk.contains("name = \"qa\""), "{disk}");

    // Tạo trùng tên ⇒ 409.
    let (status, json) = request_json(
        &app,
        "POST",
        "/api/settings/roles",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code_of(&json), "role_exists");

    // Sửa role: thêm forbid_tags.
    let body = format!(
        r#"{{"tool_tags":["dev-read"],"forbid_tags":["dev-write"],"password":"{PASSWORD}"}}"#
    );
    let (status, json) = request_json(
        &app,
        "PUT",
        "/api/settings/roles/qa",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {json}");
    let roles = json
        .get("roles")
        .and_then(serde_json::Value::as_array)
        .unwrap();
    assert_eq!(
        roles[0]
            .get("forbid_tags")
            .and_then(serde_json::Value::as_array)
            .unwrap()
            .len(),
        1
    );

    // Sửa role không tồn tại ⇒ 404.
    let (status, _) = request_json(
        &app,
        "PUT",
        "/api/settings/roles/nope",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn roles_delete_blocked_when_in_use() {
    let (_dir, _toml, app) = fixture(Some(("web:admin", "administrator")));
    let token = login(&app).await;
    // Tạo role qa + gán identity web:qa vào qa.
    let body = format!(r#"{{"name":"qa","tool_tags":["dev-read"],"password":"{PASSWORD}"}}"#);
    let (status, _) = request_json(
        &app,
        "POST",
        "/api/settings/roles",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Tạo role administrator trên đĩa trước khi gán (guard chống tự-khoá kiểm
    // tra đĩa — fixture BEAN_TOML tối thiểu không có [[roles]]).
    let body = format!(r#"{{"name":"administrator","tool_tags":["*"],"password":"{PASSWORD}"}}"#);
    let (status, _) = request_json(
        &app,
        "POST",
        "/api/settings/roles",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Gán toàn bộ map (gồm cả web:admin) — API nhận map đầy đủ, không phải delta.
    let body = format!(
        r#"{{"user_roles":{{"web:admin":"administrator","web:qa":"qa"}},"password":"{PASSWORD}"}}"#
    );
    let (status, json) = request_json(
        &app,
        "POST",
        "/api/settings/roles/assignments",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {json}");
    // Xoá role đang được gán ⇒ 409 role_in_use. (Password có khoảng trắng ⇒
    // percent-encode tối thiểu cho query string.)
    let uri = format!(
        "/api/settings/roles/qa?password={}",
        PASSWORD.replace(' ', "%20")
    );
    let (status, json) = request_json(&app, "DELETE", &uri, Some(&token), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code_of(&json), "role_in_use");
    // Gỡ gán web:qa (giữ web:admin) rồi xoá được.
    let body =
        format!(r#"{{"user_roles":{{"web:admin":"administrator"}},"password":"{PASSWORD}"}}"#);
    let (status, _) = request_json(
        &app,
        "POST",
        "/api/settings/roles/assignments",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, json) = request_json(&app, "DELETE", &uri, Some(&token), None).await;
    assert_eq!(status, StatusCode::OK, "body: {json}");
    let roles = json
        .get("roles")
        .and_then(serde_json::Value::as_array)
        .unwrap();
    // Chỉ còn administrator (qa đã xoá, administrator giữ lại cho guard).
    assert_eq!(roles.len(), 1);
    assert_eq!(
        roles[0].get("name").and_then(serde_json::Value::as_str),
        Some("administrator")
    );
}

#[tokio::test]
async fn roles_assignments_rejects_unknown_role() {
    let (_dir, _toml, app) = fixture(Some(("web:admin", "administrator")));
    let token = login(&app).await;
    let body = format!(r#"{{"user_roles":{{"web:x":"ghost"}},"password":"{PASSWORD}"}}"#);
    let (status, json) = request_json(
        &app,
        "POST",
        "/api/settings/roles/assignments",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(code_of(&json), "role_not_found");
}

#[tokio::test]
async fn roles_create_rejects_reserved_name() {
    let (_dir, _toml, app) = fixture(Some(("web:admin", "administrator")));
    let token = login(&app).await;
    let body = format!(r#"{{"name":"no-access","tool_tags":[],"password":"{PASSWORD}"}}"#);
    let (status, json) = request_json(
        &app,
        "POST",
        "/api/settings/roles",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(code_of(&json), "role_reserved");
}

// ────────────────── M40 (D37): role ghim provider/model ──────────────────

/// Giống [`fixture`] nhưng cho phép chỉ định nội dung `bean.toml` trên đĩa —
/// validate role provider/model cần `[[llm.providers]]` có sẵn trong doc.
fn fixture_with_toml(
    viewer: Option<(&str, &str)>,
    toml_body: &str,
) -> (tempfile::TempDir, PathBuf, AxumRouter) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let workspace = dir.path().join("workspace");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&workspace).unwrap();
    let config_toml = dir.path().join("bean.toml");
    std::fs::write(&config_toml, toml_body).unwrap();
    let config = config_for(&data, &workspace, viewer);
    let app = build(config, Some(&config_toml));
    (dir, config_toml, app)
}

/// TOML có profile phụ `cheap` để role ghim provider/model lên nó.
const BEAN_TOML_WITH_PROFILE: &str = concat!(
    "[agent]\nworkspace = \"./workspace\"\n\n",
    "[[llm.providers]]\nname = \"cheap\"\nprovider = \"openai_compat\"\n",
    "model = \"m-re\"\nallowed_models = [\"m-re\"]\n",
    "base_url = \"http://localhost:11434/v1\"\napi_key_env = \"\"\n",
);

#[tokio::test]
async fn roles_create_update_with_provider_model_roundtrip() {
    let (_dir, toml, app) =
        fixture_with_toml(Some(("web:admin", "administrator")), BEAN_TOML_WITH_PROFILE);
    let token = login(&app).await;

    // Tạo role ghim profile `cheap` + model `m-re`.
    let body = format!(
        r#"{{"name":"qa","tool_tags":["dev-read"],"provider":"cheap","model":"m-re","password":"{PASSWORD}"}}"#
    );
    let (status, json) = request_json(
        &app,
        "POST",
        "/api/settings/roles",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {json}");
    let roles = json
        .get("roles")
        .and_then(serde_json::Value::as_array)
        .unwrap();
    assert_eq!(
        roles[0].get("provider").and_then(serde_json::Value::as_str),
        Some("cheap")
    );
    assert_eq!(
        roles[0].get("model").and_then(serde_json::Value::as_str),
        Some("m-re")
    );
    let disk = std::fs::read_to_string(&toml).unwrap();
    assert!(disk.contains("provider = \"cheap\""), "{disk}");
    assert!(disk.contains("model = \"m-re\""), "{disk}");

    // Model ngoài allowed_models của profile ⇒ bị chặn 422 (D37.1, qua set_roles).
    let body = format!(
        r#"{{"name":"qa2","tool_tags":["dev-read"],"provider":"cheap","model":"m-lac","password":"{PASSWORD}"}}"#
    );
    let (status, json) = request_json(
        &app,
        "POST",
        "/api/settings/roles",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "body: {json}");
    assert_eq!(code_of(&json), "settings_rejected");

    // Sửa: giữ provider, bỏ model (null) ⇒ DTO trả model null, đĩa mất `model`.
    let body = format!(
        r#"{{"tool_tags":["dev-read"],"provider":"cheap","model":null,"password":"{PASSWORD}"}}"#
    );
    let (status, json) = request_json(
        &app,
        "PUT",
        "/api/settings/roles/qa",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {json}");
    let roles = json
        .get("roles")
        .and_then(serde_json::Value::as_array)
        .unwrap();
    assert_eq!(
        roles[0].get("provider").and_then(serde_json::Value::as_str),
        Some("cheap")
    );
    assert_eq!(
        roles[0].get("model"),
        Some(&serde_json::Value::Null),
        "model bị bỏ sẽ được clear"
    );

    // Sửa: bỏ cả hai (không gửi trường) ⇒ role trở về dùng provider toàn cục.
    let body = format!(r#"{{"tool_tags":["dev-read"],"password":"{PASSWORD}"}}"#);
    let (status, json) = request_json(
        &app,
        "PUT",
        "/api/settings/roles/qa",
        Some(&token),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {json}");
    let roles = json
        .get("roles")
        .and_then(serde_json::Value::as_array)
        .unwrap();
    assert_eq!(
        roles[0].get("provider"),
        Some(&serde_json::Value::Null),
        "provider bị bỏ sẽ được clear"
    );
    let disk = std::fs::read_to_string(&toml).unwrap();
    assert!(
        !disk.contains("provider = \"cheap\""),
        "đĩa phải mất provider của role: {disk}"
    );
}
