//! Black-box tests cho `POST /api/streamer/offer` và `GET /api/streamer/cameras`
//! — proxy signaling trang Camera (D33.8, đa camera cameras.toml).
//!
//! # Trọng tâm
//!
//! * 401 khi chưa đăng nhập — proxy đứng sau cùng hàng rào cookie với mọi `/api`;
//! * offer hỏng (thiếu `type`, `sdp` rỗng) bị từ chối 400 **ngay tại Bean**,
//!   không rờ relay;
//! * relay trả answer 200 → proxy trả nguyên answer (JSON `{type,sdp}`);
//! * `camera` trong body được forward nguyên đến relay (đa camera);
//! * relay từ chối 409/501 → giữ nguyên mã HTTP, gói JSON lỗi `{code,message}`;
//! * relay không chạy → 502 `relay_unreachable`, UI hiện hướng dẫn khởi động.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::sync::Arc;

use axum::Router as AxumRouter;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use bean_core::{Router, RouterDeps};
use bean_llm::FakeProvider;
use bean_memory::MemoryStore;
use bean_security::CapWorkspace;
use bean_skills::SkillCatalog;
use bean_tools::ToolRegistry;
use bean_types::{Config, LlmResponse};
use bean_web::{
    AuthService, NoopRebind, ProcessRestart, WebState, WebStateDeps, build_router, set_password,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const PASSWORD: &str = "correct horse battery staple";
const ORIGIN: &str = "http://127.0.0.1:7878";

/// Relay giả không xử lý gì: mọi test tự mount mock của mình.
struct Fixture {
    _dir: tempfile::TempDir,
    app: AxumRouter,
}

fn config_for(data: &Path, workspace: &Path, relay: &str) -> Config {
    let mut config = Config::default();
    config.data.dir = data.to_path_buf();
    config.agent.workspace = workspace.to_path_buf();
    config.web.public_origin = ORIGIN.to_string();
    config.web.session_ttl_hours = 1;
    config.agent.allowed_users = vec!["web:admin".to_string()];
    config.streamer.http = relay.to_string();
    config.validate().unwrap();
    config
}

fn sandbox_mode_cell() -> Arc<tokio::sync::watch::Sender<bean_types::config::SandboxMode>> {
    let (tx, _rx) = tokio::sync::watch::channel(bean_types::config::SandboxMode::Docker);
    Arc::new(tx)
}

struct NoRestart;

impl ProcessRestart for NoRestart {
    fn request(&self) -> bool {
        false
    }
}

async fn build(relay: &str) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let workspace = dir.path().join("workspace");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&workspace).unwrap();
    let config = config_for(&data, &workspace, relay);

    set_password(&config.data.dir, PASSWORD, None).unwrap();
    let store: Arc<dyn bean_memory::Store> = Arc::new(MemoryStore::new());
    let cap_workspace = Arc::new(CapWorkspace::open(config.agent.workspace.clone()).unwrap());
    let registry = ToolRegistry::with_workspace(cap_workspace.clone());
    let draft_dir = config.agent.workspace.join("skills/_drafts");
    let skills = SkillCatalog::load_with_paths(&[], draft_dir.clone(), draft_dir);
    let router = Arc::new(Router::new(RouterDeps {
        config_path: None,
        default_profile: config.llm.as_profile(),
        config: config.clone(),
        store: store.clone(),
        registry: Arc::new(registry),
        llm: Arc::new(FakeProvider::new(vec![LlmResponse::default()])),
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
        workspace: Some(cap_workspace),
        speech: None,
        rebind: Arc::new(NoopRebind),
        restart: Arc::new(NoRestart),
        os_auth: Arc::new(bean_security::FakeOsAuth::default()),
        sandbox_mode: sandbox_mode_cell(),
    })
    .unwrap();
    Fixture {
        _dir: dir,
        app: build_router(state),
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

async fn post_offer(app: &AxumRouter, cookie: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri("/api/streamer/offer")
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("bean_session={cookie}"))
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let payload = response.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
    (status, json)
}

async fn get_cameras(app: &AxumRouter, cookie: Option<&str>) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("GET")
        .uri("/api/streamer/cameras")
        .header(header::HOST, "127.0.0.1:7878")
        .header(header::ORIGIN, ORIGIN);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, format!("bean_session={cookie}"));
    }
    let request = builder.body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let payload = response.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&payload).unwrap_or(Value::Null);
    (status, json)
}

fn offer_body() -> Value {
    json!({"type": "offer", "sdp": "v=0\r\no=- 0 0 IN IP4 127.0.0.1\r\n"})
}

fn offer_body_camera(camera: &str) -> Value {
    json!({"type": "offer", "sdp": "v=0\r\no=- 0 0 IN IP4 127.0.0.1\r\n", "camera": camera})
}

#[tokio::test]
async fn without_session_is_unauthorized() {
    let fixture = build("127.0.0.1:1").await;
    let (status, _) = post_offer(&fixture.app, "khong-hop-le", offer_body()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn malformed_offer_is_rejected_without_touching_relay() {
    let server = MockServer::start().await;
    // Không mount mock nào: relay bị chạm sẽ trả 404 mặc định của wiremock → nếu
    // proxy forward thì test chết với mã không đúng 400.
    let fixture = build(server.uri().trim_start_matches("http://")).await;
    let cookie = login(&fixture.app).await;

    // Thiếu trường `type` — axum từ chối ở tầng extractor với 422, handler không thấy.
    let (status, _) = post_offer(&fixture.app, &cookie, json!({"sdp": "v=0"})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Đủ trường nhưng sdp rỗng — handler kiểm trước khi forward, trả 400 của Bean.
    let (status, payload) = post_offer(
        &fixture.app,
        &cookie,
        json!({"type": "offer", "sdp": "   "}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(payload["code"], "invalid_offer");
}

#[tokio::test]
async fn relay_answer_is_forwarded_verbatim() {
    let server = MockServer::start().await;
    let answer = json!({"type": "answer", "sdp": "v=0\r\na=candidate:1 udp 1 192.168.1.16 5000 typ host\r\n"});
    Mock::given(method("POST"))
        .and(path("/api/offer"))
        .and(body_json(offer_body()))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer.clone()))
        .mount(&server)
        .await;
    let fixture = build(server.uri().trim_start_matches("http://")).await;
    let cookie = login(&fixture.app).await;

    let (status, payload) = post_offer(&fixture.app, &cookie, offer_body()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(payload, answer);
}

#[tokio::test]
async fn relay_conflict_keeps_status_and_maps_error_shape() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/offer"))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({
            "error": "session_active",
            "detail": "A stream session is already active (one peer at a time)."
        })))
        .mount(&server)
        .await;
    let fixture = build(server.uri().trim_start_matches("http://")).await;
    let cookie = login(&fixture.app).await;

    let (status, payload) = post_offer(&fixture.app, &cookie, offer_body()).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(payload["code"], "relay_rejected");
    assert!(
        payload["message"]
            .as_str()
            .unwrap()
            .contains("already active")
    );
}

#[tokio::test]
async fn relay_down_is_bad_gateway_with_hint() {
    // Port chắc chắn đóng: bind rồi drop listener.
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let fixture = build(&format!("127.0.0.1:{port}")).await;
    let cookie = login(&fixture.app).await;

    let (status, payload) = post_offer(&fixture.app, &cookie, offer_body()).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(payload["code"], "relay_unreachable");
}

#[tokio::test]
async fn relay_garbage_answer_is_bad_gateway() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/offer"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"unexpected": true})))
        .mount(&server)
        .await;
    let fixture = build(server.uri().trim_start_matches("http://")).await;
    let cookie = login(&fixture.app).await;

    let (status, payload) = post_offer(&fixture.app, &cookie, offer_body()).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(payload["code"], "relay_invalid_response");
}

#[tokio::test]
async fn offer_camera_id_is_forwarded_to_relay() {
    let server = MockServer::start().await;
    let answer = json!({"type": "answer", "sdp": "v=0\r\n"});
    // Relay phải NHẬN được id camera — mock chết nếu body không đúng camera này.
    Mock::given(method("POST"))
        .and(path("/api/offer"))
        .and(body_json(offer_body_camera("som-ngoai")))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer.clone()))
        .mount(&server)
        .await;
    let fixture = build(server.uri().trim_start_matches("http://")).await;
    let cookie = login(&fixture.app).await;

    let (status, payload) = post_offer(&fixture.app, &cookie, offer_body_camera("som-ngoai")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(payload, answer);
}

#[tokio::test]
async fn cameras_without_session_is_unauthorized() {
    let fixture = build("127.0.0.1:1").await;
    let (status, _) = get_cameras(&fixture.app, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn cameras_endpoint_proxies_relay_list() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/cameras"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "cameras": [
                {"id": "cua-truoc", "name": "Camera cửa trước", "active": false},
                {"id": "som-ngoai", "name": "som-ngoai", "active": true}
            ]
        })))
        .mount(&server)
        .await;
    let fixture = build(server.uri().trim_start_matches("http://")).await;
    let cookie = login(&fixture.app).await;

    let (status, payload) = get_cameras(&fixture.app, Some(&cookie)).await;
    assert_eq!(status, StatusCode::OK);
    let cameras = payload["cameras"].as_array().unwrap();
    assert_eq!(cameras.len(), 2);
    assert_eq!(cameras[0]["id"], "cua-truoc");
    assert_eq!(cameras[0]["name"], "Camera cửa trước");
    assert_eq!(cameras[0]["active"], false);
    assert_eq!(cameras[1]["id"], "som-ngoai");
    assert_eq!(cameras[1]["active"], true);
}

#[tokio::test]
async fn cameras_endpoint_relay_rejection_keeps_status() {
    let server = MockServer::start().await;
    // Relay chưa cấu hình camera ⇒ 501 — proxy giữ nguyên mã, gói chuẩn Bean.
    Mock::given(method("GET"))
        .and(path("/api/cameras"))
        .respond_with(ResponseTemplate::new(501).set_body_json(json!({
            "error": "media_pipeline_unavailable",
            "detail": "No cameras configured."
        })))
        .mount(&server)
        .await;
    let fixture = build(server.uri().trim_start_matches("http://")).await;
    let cookie = login(&fixture.app).await;

    let (status, payload) = get_cameras(&fixture.app, Some(&cookie)).await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    assert_eq!(payload["code"], "relay_rejected");
    assert!(payload["message"].as_str().unwrap().contains("cameras"));
}

#[tokio::test]
async fn cameras_endpoint_relay_down_is_bad_gateway() {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let fixture = build(&format!("127.0.0.1:{port}")).await;
    let cookie = login(&fixture.app).await;

    let (status, payload) = get_cameras(&fixture.app, Some(&cookie)).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(payload["code"], "relay_unreachable");
}
