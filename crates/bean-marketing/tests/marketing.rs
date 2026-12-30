//! M24 — Marketing agent: tách domain, publish luôn hỏi, draft không gọi mạng.
//!
//! Bằng chứng cho ba yêu cầu kiểm thử bắt buộc của `Plan.md`:
//! 1. `marketing_role_sees_only_marketing_tools` — role `marketing` **không thấy/gọi
//!    được** tool ngoài tag `marketing-*`, kể cả `write_file`/`run_shell`.
//! 2. `publish_always_needs_confirm_even_after_session_allow` — gọi `marketing_publish`
//!    **luôn** yêu cầu Confirm, kể cả khi đã cho phép trong phiên ở lần trước.
//! 3. `draft_writes_file_without_any_network_call` — `marketing_draft` chỉ ghi file.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use bean_marketing::{
    BearerPoster, MAX_UPLOAD_BYTES, MarketingPublishParams, PublishAction, PublishClient,
    PublishError, TIKTOK_MAX_UPLOAD_BYTES, TokenResolver, UploadMedia, marketing_draft,
    marketing_publish,
};
use bean_memory::traits::SocialStore as _;
use bean_memory::{MemoryStore, NewSocialAccount, SocialAccountPatch, Store};
use bean_security::{CapWorkspace, FetchedPage, PolicyDecision, SessionPolicy, decide};
use bean_tools::{ToolCtx, ToolRegistry};
use bean_types::config::{MarketingConfig, RoleConfig};
use bean_types::{Config, Risk, RolePermissions, SessionId};
use secrecy::{ExposeSecret, SecretString};
use tokio_util::sync::CancellationToken;

const MARKETING_TAGS: [&str; 3] = ["marketing-read", "marketing-draft", "marketing-publish"];

fn ctx(workspace: &std::path::Path) -> ToolCtx {
    ToolCtx::for_project(
        Arc::new(CapWorkspace::open(workspace.to_path_buf()).unwrap()),
        SessionId::new(1),
        CancellationToken::new(),
        Arc::new(AtomicBool::new(false)),
    )
}

/// Quyền của vai trò marketing như khai trong cấu hình mẫu.
fn marketing_perms() -> RolePermissions {
    let set = || BTreeSet::from(MARKETING_TAGS.map(String::from));
    RolePermissions::restricted_to("marketing", set(), set())
}

fn marketing_role_config() -> RoleConfig {
    RoleConfig {
        name: "marketing".into(),
        tool_tags: MARKETING_TAGS.iter().map(|t| (*t).to_string()).collect(),
        allowed_tool_tags: MARKETING_TAGS.iter().map(|t| (*t).to_string()).collect(),
        forbid_tags: vec![],
        context_budget_tokens: None,
        daily_token_budget: None,
        provider: None,
        model: None,
    }
}

/// Registry chứa tool của **nhiều domain**, để chứng minh marketing bị chặn đúng chỗ.
fn domain_registry(workspace: &std::path::Path) -> ToolRegistry {
    let ws = Arc::new(CapWorkspace::open(workspace.to_path_buf()).unwrap());
    let mut reg = ToolRegistry::with_workspace(ws);
    for tool in bean_tools::builtin::file_tools() {
        reg.register(tool).unwrap();
    }
    reg.register(marketing_draft()).unwrap();
    reg.register(marketing_publish(PublishClient::new(
        &MarketingConfig::default(),
        None,
    )))
    .unwrap();
    reg
}

/// (1) Role `marketing` chỉ thấy tool `marketing-*` — không thấy tool của domain khác.
#[test]
fn marketing_role_sees_only_marketing_tools() {
    let dir = tempfile::tempdir().unwrap();
    let reg = domain_registry(dir.path());
    let seen: Vec<String> = reg
        .specs_visible_to(&marketing_perms())
        .into_iter()
        .map(|spec| spec.name)
        .collect();

    for expected in ["marketing_draft", "marketing_publish"] {
        assert!(
            seen.contains(&expected.to_string()),
            "phải thấy {expected}: {seen:?}"
        );
    }
    // Tool của domain khác phải bị ẩn — kể cả tool an toàn.
    for hidden in ["read_file", "write_file", "list_dir"] {
        assert!(
            !seen.contains(&hidden.to_string()),
            "marketing KHÔNG được thấy tool `{hidden}`: {seen:?}"
        );
    }
}

/// (1b) Chốt chặn thứ hai ở tầng thực thi: model bịa tên tool cũng không chạy được.
#[test]
fn marketing_cannot_call_other_domains_even_by_inventing_the_name() {
    let dir = tempfile::tempdir().unwrap();
    let reg = domain_registry(dir.path());
    let perms = marketing_perms();
    for blocked in [
        "read_file",
        "write_file",
        "run_shell",
        "security_scan",
        "billing_read_cost",
    ] {
        assert!(
            !reg.allows(blocked, &perms),
            "marketing không được gọi `{blocked}`"
        );
    }
    assert!(reg.allows("marketing_draft", &perms));
}

/// Role cũ **không bị ảnh hưởng** khi thêm cơ chế danh sách trắng (rỗng = hành vi M21).
#[test]
fn roles_without_allowlist_keep_seeing_untagged_tools() {
    let dir = tempfile::tempdir().unwrap();
    let reg = domain_registry(dir.path());
    let perms = RolePermissions::restricted_to(
        "developer",
        BTreeSet::from(["dev-write".to_string()]),
        BTreeSet::new(),
    );
    let seen: Vec<String> = reg
        .specs_visible_to(&perms)
        .into_iter()
        .map(|spec| spec.name)
        .collect();
    assert!(
        seen.contains(&"read_file".to_string()),
        "role không có danh sách trắng vẫn thấy tool untagged như cũ: {seen:?}"
    );
}

/// (2) `marketing_publish` LUÔN Dangerous ⇒ không có "cho phép trong phiên" (mục 7.2).
#[test]
fn publish_always_needs_confirm_even_after_session_allow() {
    let tool = marketing_publish(PublishClient::new(&MarketingConfig::default(), None));
    let args = serde_json::json!({ "text": "bài đăng" });
    assert_eq!(tool.risk(&args), Risk::Dangerous);

    let session = SessionPolicy::default();
    assert_eq!(
        decide(
            "marketing_publish",
            tool.risk(&args),
            &args,
            false,
            &session
        ),
        PolicyDecision::NeedsConfirm {
            allow_in_session: false
        }
    );
    // Người dùng đã "cho phép trong phiên" ⇒ vẫn phải hỏi.
    session.allow("marketing_publish");
    assert_eq!(
        decide(
            "marketing_publish",
            tool.risk(&args),
            &args,
            false,
            &session
        ),
        PolicyDecision::NeedsConfirm {
            allow_in_session: false
        },
        "M24: publish KHÔNG BAO GIỜ được cho phép trong phiên"
    );
}

/// (3) `marketing_draft` chỉ ghi file, không có đường gọi mạng nào.
#[tokio::test]
async fn draft_writes_file_without_any_network_call() {
    let dir = tempfile::tempdir().unwrap();
    let tool = marketing_draft();
    let out = tool
        .call(
            &ctx(dir.path()),
            serde_json::json!({ "title": "launch-q3", "body": "Nội dung bản nháp" }),
        )
        .await
        .expect("lưu bản nháp phải chạy được");
    assert!(out.contains("launch-q3"), "{out}");

    let saved = dir.path().join("drafts/launch-q3.md");
    assert!(saved.exists(), "phải ghi file vào drafts/");
    assert_eq!(
        std::fs::read_to_string(&saved).unwrap(),
        "Nội dung bản nháp"
    );
    // Rủi ro `Confirm`, không phải `Dangerous`: chỉ ghi file trong workspace đã jail.
    assert_eq!(
        tool.risk(&serde_json::json!({ "title": "x", "body": "y" })),
        Risk::Confirm
    );
}

/// Không ghi đè âm thầm — phải có `overwrite = true`.
#[tokio::test]
async fn draft_refuses_to_overwrite_silently() {
    let dir = tempfile::tempdir().unwrap();
    let tool = marketing_draft();
    let args = serde_json::json!({ "title": "bai", "body": "v1" });
    tool.call(&ctx(dir.path()), args.clone()).await.unwrap();

    let err = tool
        .call(&ctx(dir.path()), args.clone())
        .await
        .expect_err("phải từ chối ghi đè khi chưa cho phép");
    assert!(err.to_string().contains("overwrite"), "{err}");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("drafts/bai.md")).unwrap(),
        "v1",
        "nội dung cũ phải được giữ nguyên"
    );
}

/// `title` là đường dẫn ⇒ từ chối ở tầng tham số (không đợi tới file jail).
#[tokio::test]
async fn draft_rejects_path_traversal_in_title() {
    let dir = tempfile::tempdir().unwrap();
    let tool = marketing_draft();
    for bad in ["../escape", "a/b", "..", ""] {
        let err = tool
            .call(
                &ctx(dir.path()),
                serde_json::json!({ "title": bad, "body": "x" }),
            )
            .await
            .expect_err("title chứa đường dẫn phải bị từ chối");
        assert!(err.to_string().contains("title"), "{bad}: {err}");
    }
}

/// Chưa cấu hình ⇒ **chế độ stub**: nói rõ chưa đăng gì, không giả vờ thành công.
#[tokio::test]
async fn publish_stub_does_not_pretend_to_have_posted() {
    let dir = tempfile::tempdir().unwrap();
    let tool = marketing_publish(PublishClient::new(&MarketingConfig::default(), None));
    let out = tool
        .call(&ctx(dir.path()), serde_json::json!({ "text": "bài" }))
        .await
        .expect("stub phải trả về thông báo, không lỗi");
    assert!(out.contains("CHƯA CẤU HÌNH"), "{out}");
    assert!(out.contains("chưa có gì được đăng"), "{out}");
}

/// Cấu hình đủ nhưng endpoint không tồn tại ⇒ lỗi phải bọc untrusted (đã chạm nguồn ngoài lõi).
#[tokio::test]
async fn publish_error_is_wrapped_as_untrusted() {
    let dir = tempfile::tempdir().unwrap();
    let config = MarketingConfig {
        enabled: true,
        api_key_env: "MKT_TEST_KEY".into(),
        // `.invalid` không bao giờ phân giải được ⇒ chắc chắn lỗi, không gửi tới host thật.
        base_url: Some("https://marketing-test.invalid/v2/posts".into()),
        text_field: "text".into(),
    };
    let tool = marketing_publish(PublishClient::new(
        &config,
        Some(secrecy::SecretString::from("k")),
    ));
    let seen = Arc::new(AtomicBool::new(false));
    let c = ToolCtx::for_project(
        Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap()),
        SessionId::new(1),
        CancellationToken::new(),
        seen.clone(),
    );
    let err = tool
        .call(&c, serde_json::json!({ "text": "bài" }))
        .await
        .expect_err("endpoint không tồn tại thì phải lỗi");
    assert!(
        err.to_string().contains("<untrusted_content>"),
        "lỗi từ nguồn ngoài lõi phải bọc untrusted: {err}"
    );
    assert!(
        seen.load(Ordering::SeqCst),
        "phải bật cờ untrusted kể cả ở nhánh lỗi"
    );
}

/// `validate_marketing`: credential phải RIÊNG (D15.3).
#[test]
fn marketing_credential_must_not_be_shared() {
    let mut config = Config::default();
    config.marketing.api_key_env = "ANTHROPIC_API_KEY".into();
    let err = config
        .validate()
        .expect_err("trùng với key LLM phải bị từ chối");
    assert!(err.to_string().contains("riêng"), "{err}");

    config.marketing.api_key_env = "TELEGRAM_BOT_TOKEN".into();
    let err = config
        .validate()
        .expect_err("trùng với token Telegram phải bị từ chối");
    assert!(err.to_string().contains("riêng"), "{err}");

    config.marketing.api_key_env = "MARKETING_POST_ONLY_KEY".into();
    config.validate().expect("biến riêng thì hợp lệ");
}

/// Danh sách trắng không có tag nào được cấp ⇒ cấu hình im lặng, phải chặn lúc load.
#[test]
fn allowlist_without_matching_granted_tag_is_rejected() {
    let mut config = Config {
        roles: vec![RoleConfig {
            tool_tags: vec!["dev-write".into()],
            ..marketing_role_config()
        }],
        ..Config::default()
    };
    let err = config
        .validate()
        .expect_err("phải chặn role không thấy tool nào");
    assert!(err.to_string().contains("không thấy tool nào"), "{err}");
}

/// Tag `*` trong danh sách trắng là mâu thuẫn — phải chặn.
#[test]
fn wildcard_in_allowlist_is_rejected() {
    let mut config = Config {
        roles: vec![RoleConfig {
            tool_tags: vec!["*".into()],
            allowed_tool_tags: vec!["*".into()],
            ..marketing_role_config()
        }],
        ..Config::default()
    };
    let err = config
        .validate()
        .expect_err("`*` trong allowlist phải bị từ chối");
    assert!(err.to_string().contains("allowed_tool_tags"), "{err}");
}

/// Cấu hình mẫu phải parse và validate được — bảo đảm ví dụ trong tài liệu luôn chạy được.
#[test]
fn example_marketing_role_validates() {
    let mut user_roles = std::collections::BTreeMap::new();
    user_roles.insert("web:content".to_string(), "marketing".to_string());
    let mut config = Config {
        agent: bean_types::config::AgentConfig {
            user_roles,
            ..Default::default()
        },
        roles: vec![marketing_role_config()],
        ..Config::default()
    };
    config
        .validate()
        .expect("role marketing trong cấu hình mẫu phải hợp lệ");

    let perms = config.permissions_for("web:content");
    assert_eq!(perms.role, "marketing");
    assert!(perms.allowed_tool_tags.contains("marketing-publish"));
}

// ────────────── M37: publish theo tài khoản trong sổ ──────────────
//
// SSRF của `SafeHttpClient` chủ ý chặn loopback (mục 15.5) nên wiremock không thể
// đứng sau đường HTTP thật — vì vậy test cắm bản giả qua seam `BearerPoster`
// (DIP), ghi lại URL/payload/token để khẳng định chính xác đích đăng.

#[derive(Clone)]
struct RecordedCall {
    method: &'static str,
    url: String,
    payload: serde_json::Value,
    token: String,
}

/// Poster giả: ghi lại mọi lần gửi, trả body dựng sẵn.
struct FakePoster {
    calls: Mutex<Vec<RecordedCall>>,
    body: &'static str,
}

impl FakePoster {
    fn new(body: &'static str) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            body,
        }
    }

    fn recorded(&self) -> Vec<RecordedCall> {
        self.calls.lock().unwrap().clone()
    }

    fn record(
        &self,
        method: &'static str,
        url: &str,
        payload: serde_json::Value,
        token: &SecretString,
    ) {
        self.calls.lock().unwrap().push(RecordedCall {
            method,
            url: url.to_string(),
            payload,
            token: token.expose_secret().to_string(),
        });
    }

    fn respond(&self, url: &str) -> FetchedPage {
        FetchedPage {
            url: url.to_string(),
            content_type: Some("application/json".into()),
            body: self.body.as_bytes().to_vec(),
        }
    }
}

#[async_trait::async_trait]
impl BearerPoster for FakePoster {
    async fn post_bearer(
        &self,
        url: &str,
        payload: &serde_json::Value,
        token: &SecretString,
    ) -> Result<FetchedPage, bean_security::SsrfError> {
        self.record("POST", url, payload.clone(), token);
        Ok(self.respond(url))
    }

    async fn put_bearer_json(
        &self,
        url: &str,
        payload: &serde_json::Value,
        token: &SecretString,
    ) -> Result<FetchedPage, bean_security::SsrfError> {
        self.record("PUT", url, payload.clone(), token);
        Ok(self.respond(url))
    }

    async fn delete_bearer(
        &self,
        url: &str,
        token: &SecretString,
    ) -> Result<FetchedPage, bean_security::SsrfError> {
        self.record("DELETE", url, serde_json::Value::Null, token);
        Ok(self.respond(url))
    }
}

fn social_input(platform: &str, env: &str, endpoint: &str, handle: &str) -> NewSocialAccount {
    NewSocialAccount {
        platform: platform.into(),
        label: format!("{platform} test"),
        handle: handle.into(),
        credential_env: env.into(),
        endpoint: endpoint.into(),
        notes: String::new(),
    }
}

fn resolver_with(token: &'static str) -> TokenResolver {
    let token = SecretString::from(token);
    Arc::new(move |_env| Some(token.clone()))
}

fn resolver_never() -> TokenResolver {
    Arc::new(|_env| None)
}

/// Sổ có đúng các tài khoản khai báo, id tự tăng từ 1 theo thứ tự input.
async fn store_with(accounts: &[NewSocialAccount]) -> Arc<dyn Store> {
    let store = MemoryStore::new();
    for input in accounts {
        store.create_social_account(input).await.unwrap();
    }
    Arc::new(store)
}

fn client_with_accounts(
    store: Arc<dyn Store>,
    resolver: TokenResolver,
    poster: Arc<FakePoster>,
) -> PublishClient {
    PublishClient::for_tests(&MarketingConfig::default(), poster).with_accounts(store, resolver)
}

/// Lần gọi upload được ghi lại bởi [`FakeUploader`].
#[derive(Clone)]
struct RecordedUpload {
    init_url: String,
    init_payload: serde_json::Value,
    upload_url: String,
    content_type: String,
    bytes_len: usize,
    token: String,
}

/// Bản giả cài đủ seam upload: trả URL phiên cố định và body video resource.
#[derive(Default)]
struct FakeUploader {
    calls: Mutex<Vec<RecordedUpload>>,
}

impl FakeUploader {
    fn recorded(&self) -> Vec<RecordedUpload> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl BearerPoster for FakeUploader {
    async fn post_bearer(
        &self,
        url: &str,
        payload: &serde_json::Value,
        _token: &SecretString,
    ) -> Result<FetchedPage, bean_security::SsrfError> {
        Ok(FetchedPage {
            url: url.to_string(),
            content_type: Some("application/json".into()),
            body: serde_json::to_vec(payload).unwrap_or_default(),
        })
    }

    async fn post_bearer_resumable(
        &self,
        url: &str,
        payload: &serde_json::Value,
        token: &SecretString,
    ) -> Result<String, bean_security::SsrfError> {
        self.calls.lock().unwrap().push(RecordedUpload {
            init_url: url.to_string(),
            init_payload: payload.clone(),
            upload_url: "https://upload.example.com/session-1".into(),
            content_type: String::new(),
            bytes_len: 0,
            token: token.expose_secret().to_string(),
        });
        Ok("https://upload.example.com/session-1".into())
    }

    async fn put_bearer_binary(
        &self,
        url: &str,
        body: Vec<u8>,
        content_type: &str,
        token: &SecretString,
    ) -> Result<FetchedPage, bean_security::SsrfError> {
        let mut guard = self.calls.lock().unwrap();
        let last = guard.last_mut().expect("phải có bước init trước PUT");
        last.content_type = content_type.to_string();
        last.bytes_len = body.len();
        last.token = token.expose_secret().to_string();
        drop(guard);
        Ok(FetchedPage {
            url: url.to_string(),
            content_type: Some("application/json".into()),
            body: br#"{"id":"vid-1"}"#.to_vec(),
        })
    }
}

fn account_params(id: i64) -> MarketingPublishParams {
    MarketingPublishParams {
        text: "hello".into(),
        title: None,
        account_id: Some(id),
        file_path: None,
        action: PublishAction::default(),
        post_id: None,
        tiktok_options: None,
    }
}

/// (M37-1) Tài khoản đang tắt hoặc id lạ ⇒ `AccountNotFound`, không chạm HTTP.
#[tokio::test]
async fn account_publish_rejects_disabled_or_unknown_account() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[
        social_input("x", "BEAN_T_X", "", "@bean"),
        social_input("facebook", "BEAN_T_FB", "", "@page"),
    ])
    .await;
    // Tắt tài khoản facebook (id 2) — admin chủ ý rút kênh đăng.
    store
        .update_social_account(
            2,
            &SocialAccountPatch {
                enabled: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let client = client_with_accounts(store, resolver_with("tok"), poster.clone());

    for id in [2_i64, 999] {
        let err = client
            .publish(&account_params(id))
            .await
            .expect_err("tài khoản tắt/lạ phải bị từ chối");
        assert!(
            matches!(err, PublishError::AccountNotFound(got) if got == id),
            "id={id}: {err}"
        );
    }
    assert!(poster.recorded().is_empty(), "không được chạm HTTP");
}

/// (M37-2) Thiếu token ⇒ lỗi nêu đúng tên biến, không chạm HTTP.
#[tokio::test]
async fn account_publish_missing_token_names_env_variable() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("x", "BEAN_T_X", "", "@bean")]).await;
    let client = client_with_accounts(store, resolver_never(), poster.clone());
    let err = client
        .publish(&account_params(1))
        .await
        .expect_err("thiếu token phải lỗi");
    assert!(
        matches!(err, PublishError::MissingToken(ref env) if env == "BEAN_T_X"),
        "{err}"
    );
    assert!(poster.recorded().is_empty());
}

/// (M37-3) Preset X: đúng URL `api.x.com/2/tweets`, trường `text`, bearer đúng token.
#[tokio::test]
async fn account_publish_x_uses_preset_url_and_field() {
    let poster = Arc::new(FakePoster::new(r#"{"data":{"id":"123"}}"#));
    let store = store_with(&[social_input("x", "BEAN_T_X", "", "@bean")]).await;
    let client = client_with_accounts(store, resolver_with("tok-x"), poster.clone());
    let out = client
        .publish(&MarketingPublishParams {
            text: "Xin chào".into(),
            title: Some("Tiêu đề".into()),
            account_id: Some(1),
            file_path: None,
            action: PublishAction::default(),
            post_id: None,
            tiktok_options: None,
        })
        .await
        .expect("đăng qua preset X phải chạy được");
    let calls = poster.recorded();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].url, "https://api.x.com/2/tweets");
    assert_eq!(calls[0].payload["text"], "Xin chào");
    assert_eq!(calls[0].payload["title"], "Tiêu đề");
    assert_eq!(calls[0].token, "tok-x");
    assert!(
        out.contains("123"),
        "phải trả nguyên response nền tảng: {out}"
    );
}

/// (M37-4) Preset Facebook: thiếu handle ⇒ từ chối; có handle ⇒ đúng URL Graph API,
/// trường `message`.
#[tokio::test]
async fn account_publish_facebook_requires_handle_then_uses_graph_url() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("facebook", "BEAN_T_FB", "", "")]).await;
    let client = client_with_accounts(store, resolver_with("tok"), poster.clone());
    let err = client
        .publish(&account_params(1))
        .await
        .expect_err("facebook thiếu handle phải lỗi");
    assert!(matches!(err, PublishError::MissingHandle), "{err}");
    assert!(poster.recorded().is_empty());

    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("facebook", "BEAN_T_FB2", "", "page-id")]).await;
    let client = client_with_accounts(store, resolver_with("tok-fb"), poster.clone());
    client.publish(&account_params(1)).await.unwrap();
    let calls = poster.recorded();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].url,
        "https://graph.facebook.com/v21.0/page-id/feed"
    );
    assert_eq!(calls[0].payload["message"], "hello");
    assert_eq!(calls[0].token, "tok-fb");
}

/// (M37-5) TikTok/YouTube có preset, không cần endpoint riêng ⇒ đăng trực tiếp qua URL preset.
#[tokio::test]
async fn account_publish_tiktok_and_youtube_use_preset() {
    let cases = [
        (
            "tiktok",
            "BEAN_T_TT",
            "https://open.tiktokapis.com/v2/post/publish/video/init/",
        ),
        (
            "youtube",
            "BEAN_T_YT",
            "https://youtube.googleapis.com/youtube/v3/videos",
        ),
    ];
    for (platform, env, expected_url) in cases {
        let poster = Arc::new(FakePoster::new(r#"{"ok":true}"#));
        let store = store_with(&[social_input(platform, env, "", "@bean")]).await;
        let client = client_with_accounts(store, resolver_with("tok"), poster.clone());
        client
            .publish(&account_params(1))
            .await
            .expect("{platform} preset phải đăng thành công");
        let calls = poster.recorded();
        assert_eq!(calls.len(), 1, "{platform}: gọi đúng 1 lần");
        assert_eq!(calls[0].url, expected_url, "{platform}: URL preset đúng");
        assert_eq!(
            calls[0].payload["text"], "hello",
            "{platform}: trường text đúng"
        );
        assert_eq!(calls[0].token, "tok", "{platform}: token đúng");
    }
}

/// (M37-6) Endpoint riêng đè preset: đăng tới đích đã đặt, trường nội dung theo cấu hình.
#[tokio::test]
async fn account_publish_custom_endpoint_overrides_preset() {
    let poster = Arc::new(FakePoster::new(r#"{"ok":true}"#));
    let store = store_with(&[social_input(
        "tiktok",
        "BEAN_T_TT",
        "https://proxy.example/hook",
        "@bean",
    )])
    .await;
    let client = client_with_accounts(store, resolver_with("tok-tt"), poster.clone());
    client.publish(&account_params(1)).await.unwrap();
    let calls = poster.recorded();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].url, "https://proxy.example/hook");
    assert_eq!(calls[0].payload["text"], "hello");
    assert_eq!(calls[0].token, "tok-tt");
}

/// (M37-7) Token resolve MỖI lần gọi — không cache trong client, token thêm qua UI
/// sau khi bean start phải thấy ngay.
#[tokio::test]
async fn account_publish_resolves_token_on_every_call() {
    let counter = Arc::new(AtomicUsize::new(0));
    let seen = counter.clone();
    let resolver: TokenResolver = Arc::new(move |_env| {
        seen.fetch_add(1, Ordering::SeqCst);
        Some(SecretString::from("tok"))
    });
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("x", "BEAN_T_X", "", "@bean")]).await;
    let client = client_with_accounts(store, resolver, poster.clone());
    client.publish(&account_params(1)).await.unwrap();
    client.publish(&account_params(1)).await.unwrap();
    assert_eq!(
        counter.load(Ordering::SeqCst),
        2,
        "token phải được resolve mỗi lần gọi"
    );
    assert_eq!(poster.recorded().len(), 2);
}

/// (M37-8) Đường legacy (`account_id = None`) không bị ảnh hưởng khi đã gắn sổ:
/// chưa cấu hình `[marketing].base_url` ⇒ vẫn `NotConfigured`, không dùng nhầm tài khoản.
#[tokio::test]
async fn legacy_path_unchanged_when_registry_attached() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("x", "BEAN_T_X", "", "@bean")]).await;
    let client = client_with_accounts(store, resolver_with("tok"), poster.clone());
    let err = client
        .publish(&MarketingPublishParams {
            text: "x".into(),
            title: None,
            account_id: None,
            file_path: None,
            action: PublishAction::default(),
            post_id: None,
            tiktok_options: None,
        })
        .await
        .expect_err("legacy chưa cấu hình phải NotConfigured");
    assert!(matches!(err, PublishError::NotConfigured), "{err}");
    assert!(poster.recorded().is_empty());
}

/// (M37-9) Lỗi đường tài khoản qua tool phải bọc untrusted, nêu đúng biến token,
/// và bật cờ `untrusted_seen` (mục 15.4).
#[tokio::test]
async fn account_publish_error_via_tool_is_untrusted() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("x", "BEAN_T_X", "", "@bean")]).await;
    let client = client_with_accounts(store, resolver_never(), poster);
    let tool = marketing_publish(client);
    let seen = Arc::new(AtomicBool::new(false));
    let c = ToolCtx::for_project(
        Arc::new(CapWorkspace::open(std::env::temp_dir()).unwrap()),
        SessionId::new(1),
        CancellationToken::new(),
        seen.clone(),
    );
    let err = tool
        .call(&c, serde_json::json!({ "text": "bài", "account_id": 1 }))
        .await
        .expect_err("thiếu token phải lỗi");
    let message = err.to_string();
    assert!(message.contains("<untrusted_content>"), "{message}");
    assert!(message.contains("BEAN_T_X"), "{message}");
    assert!(seen.load(Ordering::SeqCst), "phải bật cờ untrusted");
}

/// (M37-10) Thành công qua tool: response nền tảng bọc untrusted trước khi về model.
#[tokio::test]
async fn account_publish_success_via_tool_is_untrusted() {
    let poster = Arc::new(FakePoster::new(r#"{"data":{"id":"42"}}"#));
    let store = store_with(&[social_input("x", "BEAN_T_X", "", "@bean")]).await;
    let client = client_with_accounts(store, resolver_with("tok"), poster);
    let tool = marketing_publish(client);
    let c = ToolCtx::for_project(
        Arc::new(CapWorkspace::open(std::env::temp_dir()).unwrap()),
        SessionId::new(1),
        CancellationToken::new(),
        Arc::new(AtomicBool::new(false)),
    );
    let out = tool
        .call(&c, serde_json::json!({ "text": "bài", "account_id": 1 }))
        .await
        .expect("đăng thành công phải trả response");
    assert!(out.contains("<untrusted_content>"), "{out}");
    assert!(out.contains("42"), "{out}");
}

// ────────────── Upload video YouTube (resumable 2 bước) ──────────────

/// Nền tảng khác youtube (legacy) ⇒ `upload_unsupported`, không chạm HTTP.
#[tokio::test]
async fn upload_rejects_non_youtube_platform() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("x", "BEAN_T_X", "", "handle")]).await;
    let client = client_with_accounts(store, resolver_with("tok"), poster);
    let err = client
        .publish_with_media(
            &account_params(1),
            Some(UploadMedia {
                path: "clip.mp4".into(),
                bytes: vec![0, 1, 2],
            }),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, PublishError::UploadUnsupported { .. }),
        "{err}"
    );
    assert_eq!(err.tagged(), format!("[upload_unsupported] {err}"));
}

/// File vượt trần `MAX_UPLOAD_BYTES` ⇒ `file_too_large`, không gọi mạng.
#[tokio::test]
async fn upload_rejects_oversized_media() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("youtube", "BEAN_T_YT", "", "")]).await;
    let client = client_with_accounts(store, resolver_with("tok"), poster);
    let bytes = vec![0_u8; MAX_UPLOAD_BYTES + 1];
    let err = client
        .publish_with_media(
            &account_params(1),
            Some(UploadMedia {
                path: "clip.mp4".into(),
                bytes,
            }),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, PublishError::FileTooLarge { .. }), "{err}");
}

/// Bản giả chỉ cài `post_bearer` (như test cũ) ⇒ đường upload báo seam không hỗ trợ.
#[tokio::test]
async fn upload_with_text_only_seam_reports_unsupported() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("youtube", "BEAN_T_YT", "", "")]).await;
    let client = client_with_accounts(store, resolver_with("tok"), poster);
    let err = client
        .publish_with_media(
            &account_params(1),
            Some(UploadMedia {
                path: "clip.mp4".into(),
                bytes: vec![1, 2, 3],
            }),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            PublishError::Http(bean_security::SsrfError::UploadNotSupported)
        ),
        "{err}"
    );
}

/// Đường upload 2 bước với bản giả cài đủ seam: đúng URL init, URL phiên,
/// content-type theo đuôi file và token; tài khoản youtube không cần handle.
#[tokio::test]
async fn youtube_upload_uses_two_step_resumable_flow() {
    let uploader = Arc::new(FakeUploader::default());
    let store = store_with(&[social_input("youtube", "BEAN_T_YT", "", "")]).await;
    let client = PublishClient::for_tests(&MarketingConfig::default(), uploader.clone())
        .with_accounts(store, resolver_with("tok-yt"));
    let out = client
        .publish_with_media(
            &MarketingPublishParams {
                text: "Mô tả video".into(),
                title: Some("Video mới".into()),
                account_id: Some(1),
                file_path: Some("videos/clip.mp4".into()),
                action: PublishAction::default(),
                post_id: None,
                tiktok_options: None,
            },
            Some(UploadMedia {
                path: "videos/clip.mp4".into(),
                bytes: vec![7; 1024],
            }),
        )
        .await
        .unwrap();
    assert!(out.contains("vid-1"), "{out}");

    let calls = uploader.recorded();
    assert_eq!(calls.len(), 1, "init và PUT thuộc một phiên upload");
    let call = &calls[0];
    assert_eq!(
        call.init_url,
        "https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status"
    );
    assert_eq!(call.init_payload["snippet"]["title"], "Video mới");
    assert_eq!(call.init_payload["snippet"]["description"], "Mô tả video");
    assert_eq!(call.init_payload["status"]["privacyStatus"], "private");
    assert_eq!(call.upload_url, "https://upload.example.com/session-1");
    assert_eq!(call.content_type, "video/mp4");
    assert_eq!(call.bytes_len, 1024);
    assert_eq!(call.token, "tok-yt");
}

/// Upload khi `account_id` trống (đường legacy) — không có preset upload ⇒ từ chối.
#[tokio::test]
async fn upload_with_account_id_none_is_unsupported() {
    let poster = Arc::new(FakePoster::new("{}"));
    let client = PublishClient::for_tests(&MarketingConfig::default(), poster);
    let err = client
        .publish_with_media(
            &MarketingPublishParams {
                text: "x".into(),
                title: None,
                account_id: None,
                file_path: Some("clip.mp4".into()),
                action: PublishAction::default(),
                post_id: None,
                tiktok_options: None,
            },
            Some(UploadMedia {
                path: "clip.mp4".into(),
                bytes: vec![1],
            }),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, PublishError::UploadUnsupported { .. }),
        "{err}"
    );
}

/// Qua tool: `file_path` đọc qua path jail rồi đi vào đường resumable 2 bước.
#[tokio::test]
async fn tool_upload_reads_file_from_workspace_and_uploads() {
    let uploader = Arc::new(FakeUploader::default());
    let store = store_with(&[social_input("youtube", "BEAN_T_YT", "", "")]).await;
    let client = PublishClient::for_tests(&MarketingConfig::default(), uploader.clone())
        .with_accounts(store, resolver_with("tok-yt"));
    let tool = marketing_publish(client);

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("clip.mp4"), [9_u8; 64]).unwrap();
    let c = ToolCtx::for_project(
        Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap()),
        SessionId::new(1),
        CancellationToken::new(),
        Arc::new(AtomicBool::new(false)),
    );
    let out = tool
        .call(
            &c,
            serde_json::json!({
                "text": "mô tả",
                "account_id": 1,
                "file_path": "clip.mp4"
            }),
        )
        .await
        .expect("upload phải thành công");
    assert!(out.contains("vid-1"), "{out}");
    let call = &uploader.recorded()[0];
    assert_eq!(call.bytes_len, 64);
    assert_eq!(call.content_type, "video/mp4");
}

/// Qua tool: `file_path` nằm ngoài workspace (tuyệt đối/`..`) ⇒ lỗi path jail,
/// không rò nội dung file ngoài.
#[tokio::test]
async fn tool_upload_rejects_path_outside_workspace() {
    let uploader = Arc::new(FakeUploader::default());
    let store = store_with(&[social_input("youtube", "BEAN_T_YT", "", "")]).await;
    let client = PublishClient::for_tests(&MarketingConfig::default(), uploader)
        .with_accounts(store, resolver_with("tok-yt"));
    let tool = marketing_publish(client);

    let dir = tempfile::tempdir().unwrap();
    let c = ToolCtx::for_project(
        Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap()),
        SessionId::new(1),
        CancellationToken::new(),
        Arc::new(AtomicBool::new(false)),
    );
    let err = tool
        .call(
            &c,
            serde_json::json!({
                "text": "mô tả",
                "account_id": 1,
                "file_path": "../../etc/passwd"
            }),
        )
        .await
        .expect_err("phải bị chặn bởi path jail");
    assert!(
        err.to_string().contains("workspace") || err.to_string().contains("đường dẫn"),
        "{err}"
    );
}

// ==========================================================================
// M37.7 — Lifecycle edit/delete qua `marketing_publish` (action + post_id)
// ==========================================================================

// ────────────── Upload video TikTok (M49 — FILE_UPLOAD một chunk) ──────────────

/// Lần gọi upload TikTok được ghi lại bởi [`FakeTikTok`].
#[derive(Clone)]
struct RecordedTikTok {
    init_url: String,
    init_payload: serde_json::Value,
    upload_url: String,
    content_type: String,
    bytes_len: usize,
    status_payload: serde_json::Value,
    token: String,
}

/// Bản giả TikTok: `post_bearer` trả body init cứng cho URL `…/init/` và body
/// trạng thái cứng cho URL `…/status/` (kèm cờ `status_ok` để giả lỗi hỏi
/// trạng thái); `put_bearer_binary_with_range` ghi nhận lần PUT.
struct FakeTikTok {
    calls: Mutex<Vec<RecordedTikTok>>,
    init_body: serde_json::Value,
    status_ok: bool,
}

impl Default for FakeTikTok {
    fn default() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            init_body: serde_json::json!({
                "data": {
                    "publish_id": "v-publish-1",
                    "upload_url": "https://upload.example.com/s1"
                },
                "error": { "code": "ok", "message": "" }
            }),
            status_ok: true,
        }
    }
}

impl FakeTikTok {
    fn recorded(&self) -> Vec<RecordedTikTok> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl BearerPoster for FakeTikTok {
    async fn post_bearer(
        &self,
        url: &str,
        payload: &serde_json::Value,
        token: &SecretString,
    ) -> Result<FetchedPage, bean_security::SsrfError> {
        let body = if url.contains("/init/") {
            self.calls.lock().unwrap().push(RecordedTikTok {
                init_url: url.to_string(),
                init_payload: payload.clone(),
                upload_url: String::new(),
                content_type: String::new(),
                bytes_len: 0,
                status_payload: serde_json::Value::Null,
                token: token.expose_secret().to_string(),
            });
            serde_json::to_vec(&self.init_body).unwrap_or_default()
        } else {
            // URL trạng thái — ghi nhận payload rồi trả body cứng.
            if let Some(last) = self.calls.lock().unwrap().last_mut() {
                last.status_payload = payload.clone();
            }
            if self.status_ok {
                br#"{"data":{"status":"PUBLISHED"}}"#.to_vec()
            } else {
                return Err(bean_security::SsrfError::HttpStatus {
                    status: 500,
                    body: Some("boom".into()),
                });
            }
        };
        Ok(FetchedPage {
            url: url.to_string(),
            content_type: Some("application/json".into()),
            body,
        })
    }

    async fn put_bearer_binary_with_range(
        &self,
        url: &str,
        body: Vec<u8>,
        content_type: &str,
        token: &SecretString,
    ) -> Result<FetchedPage, bean_security::SsrfError> {
        let mut guard = self.calls.lock().unwrap();
        let last = guard.last_mut().expect("phải có bước init trước PUT");
        last.upload_url = url.to_string();
        last.content_type = content_type.to_string();
        last.bytes_len = body.len();
        last.token = token.expose_secret().to_string();
        drop(guard);
        // TikTok trả 201 với body rỗng khi nhận đủ chunk.
        Ok(FetchedPage {
            url: url.to_string(),
            content_type: None,
            body: Vec::new(),
        })
    }
}

fn tiktok_account() -> NewSocialAccount {
    social_input("tiktok", "BEAN_T_TT", "", "@blackbean1909")
}

/// Đường TikTok 3 bước: init (upload_url trong body JSON) → PUT kèm range →
/// hỏi trạng thái; đúng URL, payload init (SELF_ONLY, 1 chunk) và token.
#[tokio::test]
async fn tiktok_upload_uses_init_put_status_flow() {
    let uploader = Arc::new(FakeTikTok::default());
    let store = store_with(&[tiktok_account()]).await;
    let client = PublishClient::for_tests(&MarketingConfig::default(), uploader.clone())
        .with_accounts(store, resolver_with("tok-tt"));
    let out = client
        .publish_with_media(
            &MarketingPublishParams {
                text: "Caption video".into(),
                title: Some("Tiêu đề".into()),
                account_id: Some(1),
                file_path: Some("videos/clip.mp4".into()),
                action: PublishAction::default(),
                post_id: None,
                tiktok_options: None,
            },
            Some(UploadMedia {
                path: "videos/clip.mp4".into(),
                bytes: vec![7; 1024],
            }),
        )
        .await
        .unwrap();
    assert!(out.contains("v-publish-1"), "{out}");
    assert!(out.contains("PUBLISHED"), "{out}");

    let calls = uploader.recorded();
    assert_eq!(calls.len(), 1, "init, PUT và status thuộc một phiên upload");
    let call = &calls[0];
    assert_eq!(
        call.init_url,
        "https://open.tiktokapis.com/v2/post/publish/video/init/"
    );
    assert_eq!(call.init_payload["post_info"]["title"], "Tiêu đề");
    assert_eq!(call.init_payload["post_info"]["privacy_level"], "SELF_ONLY");
    assert_eq!(call.init_payload["source_info"]["source"], "FILE_UPLOAD");
    assert_eq!(call.init_payload["source_info"]["video_size"], 1024);
    assert_eq!(call.init_payload["source_info"]["chunk_size"], 1024);
    assert_eq!(call.init_payload["source_info"]["total_chunk_count"], 1);
    assert_eq!(call.upload_url, "https://upload.example.com/s1");
    assert_eq!(call.content_type, "video/mp4");
    assert_eq!(call.bytes_len, 1024);
    assert_eq!(call.status_payload["publish_id"], "v-publish-1");
    assert_eq!(call.token, "tok-tt");
}

/// Init không trả `data.upload_url` (token sai quyền/app chưa duyệt) ⇒ lỗi
/// `upload_init_invalid`, không gọi PUT.
#[tokio::test]
async fn tiktok_upload_missing_upload_url_fails_before_put() {
    let uploader = Arc::new(FakeTikTok {
        calls: Mutex::new(Vec::new()),
        init_body: serde_json::json!({ "error": { "code": "access_token_invalid" } }),
        status_ok: true,
    });
    let store = store_with(&[tiktok_account()]).await;
    let client = PublishClient::for_tests(&MarketingConfig::default(), uploader)
        .with_accounts(store, resolver_with("tok-tt"));
    let err = client
        .publish_with_media(
            &account_params(1),
            Some(UploadMedia {
                path: "clip.mp4".into(),
                bytes: vec![1, 2, 3],
            }),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, PublishError::UploadInitInvalid), "{err}");
    assert_eq!(err.tagged(), format!("[upload_init_invalid] {err}"));
}

/// Video vượt trần 64MB một chunk của TikTok ⇒ `file_too_large`, không gọi mạng.
#[tokio::test]
async fn tiktok_upload_rejects_oversized_media() {
    let uploader = Arc::new(FakeTikTok::default());
    let store = store_with(&[tiktok_account()]).await;
    let client = PublishClient::for_tests(&MarketingConfig::default(), uploader)
        .with_accounts(store, resolver_with("tok-tt"));
    let bytes = vec![0_u8; TIKTOK_MAX_UPLOAD_BYTES + 1];
    let err = client
        .publish_with_media(
            &account_params(1),
            Some(UploadMedia {
                path: "clip.mp4".into(),
                bytes,
            }),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, PublishError::FileTooLarge { .. }), "{err}");
    assert!(err.to_string().contains("67108864"), "{err}");
}

/// Hỏi trạng thái lỗi (HTTP 500) không làm hỏng publish — file đã upload xong,
/// output vẫn có `publish_id` kèm cảnh báo.
#[tokio::test]
async fn tiktok_upload_status_failure_still_reports_publish_id() {
    let uploader = Arc::new(FakeTikTok {
        calls: Mutex::new(Vec::new()),
        init_body: serde_json::json!({
            "data": {
                "publish_id": "v-publish-2",
                "upload_url": "https://upload.example.com/s2"
            }
        }),
        status_ok: false,
    });
    let store = store_with(&[tiktok_account()]).await;
    let client = PublishClient::for_tests(&MarketingConfig::default(), uploader)
        .with_accounts(store, resolver_with("tok-tt"));
    let out = client
        .publish_with_media(
            &account_params(1),
            Some(UploadMedia {
                path: "clip.mp4".into(),
                bytes: vec![1, 2, 3],
            }),
        )
        .await
        .unwrap();
    assert!(out.contains("v-publish-2"), "{out}");
    assert!(out.contains("không hỏi được trạng thái"), "{out}");
}

/// Qua tool: `file_path` với tài khoản tiktok đọc qua path jail rồi đi đúng
/// đường TikTok 3 bước.
#[tokio::test]
async fn tool_upload_tiktok_reads_file_from_workspace() {
    let uploader = Arc::new(FakeTikTok::default());
    let store = store_with(&[tiktok_account()]).await;
    let client = PublishClient::for_tests(&MarketingConfig::default(), uploader.clone())
        .with_accounts(store, resolver_with("tok-tt"));
    let tool = marketing_publish(client);

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("clip.mp4"), [9_u8; 64]).unwrap();
    let c = ToolCtx::for_project(
        Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap()),
        SessionId::new(1),
        CancellationToken::new(),
        Arc::new(AtomicBool::new(false)),
    );
    let out = tool
        .call(
            &c,
            serde_json::json!({
                "text": "caption",
                "account_id": 1,
                "file_path": "clip.mp4"
            }),
        )
        .await
        .expect("upload phải thành công");
    assert!(out.contains("v-publish-1"), "{out}");
    let call = &uploader.recorded()[0];
    assert_eq!(call.bytes_len, 64);
    assert_eq!(call.content_type, "video/mp4");
}

// ==========================================================================
// M37.7 — Lifecycle edit/delete qua `marketing_publish` (action + post_id)
// ==========================================================================

fn edit_params(id: i64, post_id: &str) -> MarketingPublishParams {
    MarketingPublishParams {
        text: "nội dung mới".into(),
        title: None,
        account_id: Some(id),
        file_path: None,
        action: PublishAction::Edit,
        post_id: Some(post_id.into()),
        tiktok_options: None,
    }
}

fn delete_params(id: i64, post_id: &str) -> MarketingPublishParams {
    MarketingPublishParams {
        text: String::new(),
        title: None,
        account_id: Some(id),
        file_path: None,
        action: PublishAction::Delete,
        post_id: Some(post_id.into()),
        tiktok_options: None,
    }
}

/// Facebook edit: POST `/v21.0/{post_id}` với body `message` — đúng chuẩn Graph API.
#[tokio::test]
async fn facebook_edit_posts_new_message_to_post_url() {
    let poster = Arc::new(FakePoster::new(r#"{"success":true}"#));
    let store = store_with(&[social_input("facebook", "BEAN_T_FB", "", "12345")]).await;
    let client = client_with_accounts(store, resolver_with("tok-fb"), poster.clone());
    let out = client
        .edit_post(&edit_params(1, "12345_98765"))
        .await
        .expect("sửa bài Facebook phải chạy được");
    assert!(out.contains("success"), "{out}");
    let calls = poster.recorded();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "POST");
    assert_eq!(calls[0].url, "https://graph.facebook.com/v21.0/12345_98765");
    assert_eq!(calls[0].payload["message"], "nội dung mới");
    assert_eq!(calls[0].token, "tok-fb");
}

/// Facebook delete: DELETE trên cùng URL chi tiết bài.
#[tokio::test]
async fn facebook_delete_sends_delete_to_post_url() {
    let poster = Arc::new(FakePoster::new(r#"{"success":true}"#));
    let store = store_with(&[social_input("facebook", "BEAN_T_FB", "", "12345")]).await;
    let client = client_with_accounts(store, resolver_with("tok-fb"), poster.clone());
    let out = client
        .delete_post(&delete_params(1, "12345_98765"))
        .await
        .expect("xoá bài Facebook phải chạy được");
    assert!(out.contains("success"), "{out}");
    let calls = poster.recorded();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "DELETE");
    assert_eq!(calls[0].url, "https://graph.facebook.com/v21.0/12345_98765");
}

/// YouTube edit: PUT `/videos?part=snippet` với `id` trong body (không nằm ở URL).
#[tokio::test]
async fn youtube_edit_puts_snippet_with_id_in_body() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("youtube", "BEAN_T_YT", "", "")]).await;
    let client = client_with_accounts(store, resolver_with("tok-yt"), poster.clone());
    let mut params = edit_params(1, "dQw4w9WgXcQ");
    params.title = Some("Tiêu đề mới".into());
    client
        .edit_post(&params)
        .await
        .expect("sửa video YouTube phải chạy được");
    let calls = poster.recorded();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "PUT");
    assert_eq!(
        calls[0].url,
        "https://youtube.googleapis.com/youtube/v3/videos?part=snippet"
    );
    assert_eq!(calls[0].payload["id"], "dQw4w9WgXcQ");
    assert_eq!(calls[0].payload["snippet"]["title"], "Tiêu đề mới");
    assert_eq!(calls[0].payload["snippet"]["description"], "nội dung mới");
    // PUT edit KHÔNG được đổi privacyStatus — edit content, không đổi chế độ công khai.
    assert!(calls[0].payload.get("status").is_none());
}

/// YouTube delete: DELETE `/videos?id=…`; nền tảng trả 204 body rỗng ⇒ tool
/// phải trả thông báo rõ, không phải chuỗi rỗng khiến model tưởng thất bại.
#[tokio::test]
async fn youtube_delete_empty_body_becomes_explicit_confirmation() {
    let poster = Arc::new(FakePoster::new(""));
    let store = store_with(&[social_input("youtube", "BEAN_T_YT", "", "")]).await;
    let client = client_with_accounts(store, resolver_with("tok-yt"), poster);
    let out = client
        .delete_post(&delete_params(1, "dQw4w9WgXcQ"))
        .await
        .expect("xoá video YouTube phải chạy được");
    assert!(
        out.contains("dQw4w9WgXcQ") && out.contains("Đã xoá"),
        "{out}"
    );
}

/// X: edit không có API công khai ⇒ từ chối rõ ràng; delete đi đúng `/2/tweets/{id}`.
#[tokio::test]
async fn x_edit_unsupported_but_delete_uses_tweets_url() {
    let poster = Arc::new(FakePoster::new(r#"{"data":{"deleted":true}}"#));
    let store = store_with(&[social_input("x", "BEAN_T_X", "", "@bean")]).await;
    let client = client_with_accounts(store, resolver_with("tok-x"), poster.clone());
    let err = client
        .edit_post(&edit_params(1, "1234"))
        .await
        .expect_err("X không có API edit");
    assert!(matches!(err, PublishError::EditUnsupported { .. }), "{err}");
    assert!(
        poster.recorded().is_empty(),
        "bị từ chối trước khi gọi mạng"
    );

    client
        .delete_post(&delete_params(1, "1234"))
        .await
        .expect("xoá tweet phải chạy được");
    let calls = poster.recorded();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "DELETE");
    assert_eq!(calls[0].url, "https://api.x.com/2/tweets/1234");
}

/// TikTok: cả edit lẫn delete đều không có API — từ chối trước khi gọi mạng.
#[tokio::test]
async fn tiktok_edit_and_delete_are_unsupported() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("tiktok", "BEAN_T_TT", "", "")]).await;
    let client = client_with_accounts(store, resolver_with("tok-tt"), poster);
    let err = client
        .edit_post(&edit_params(1, "v1"))
        .await
        .expect_err("TikTok không có API edit");
    assert!(matches!(err, PublishError::EditUnsupported { .. }), "{err}");
    let err = client
        .delete_post(&delete_params(1, "v1"))
        .await
        .expect_err("TikTok không có API delete");
    assert!(
        matches!(err, PublishError::DeleteUnsupported { .. }),
        "{err}"
    );
}

/// Thiếu `post_id` cho edit/delete ⇒ `PostIdRequired`, không gọi mạng.
#[tokio::test]
async fn lifecycle_without_post_id_is_post_id_required() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("facebook", "BEAN_T_FB", "", "12345")]).await;
    let client = client_with_accounts(store, resolver_with("tok"), poster);
    let mut params = edit_params(1, "");
    params.post_id = None;
    let err = client
        .edit_post(&params)
        .await
        .expect_err("thiếu post_id phải bị từ chối");
    assert!(matches!(err, PublishError::PostIdRequired), "{err}");
}

/// `post_id` chứa ký tự lạ (URL injection, path traversal) ⇒ `PostIdInvalid`.
#[tokio::test]
async fn lifecycle_rejects_post_id_with_illegal_characters() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("facebook", "BEAN_T_FB", "", "12345")]).await;
    let client = client_with_accounts(store, resolver_with("tok"), poster);
    for bad in ["123?fields=access_token", "../other", "a/b", "x y", "a+b"] {
        let err = client
            .delete_post(&delete_params(1, bad))
            .await
            .expect_err("post_id lạ phải bị từ chối");
        assert!(
            matches!(err, PublishError::PostIdInvalid(_)),
            "{bad}: {err}"
        );
    }
}

/// Đường legacy (`account_id = None`) không có lifecycle — edit/delete bị từ chối.
#[tokio::test]
async fn legacy_path_rejects_edit_and_delete() {
    let poster = Arc::new(FakePoster::new("{}"));
    let client = PublishClient::for_tests(&MarketingConfig::default(), poster);
    let mut edit = edit_params(1, "123");
    edit.account_id = None;
    let err = client
        .edit_post(&edit)
        .await
        .expect_err("legacy không có edit");
    assert!(matches!(err, PublishError::EditUnsupported { .. }), "{err}");
    let mut delete = delete_params(1, "123");
    delete.account_id = None;
    let err = client
        .delete_post(&delete)
        .await
        .expect_err("legacy không có delete");
    assert!(
        matches!(err, PublishError::DeleteUnsupported { .. }),
        "{err}"
    );
}

/// Tài khoản endpoint tuỳ chỉnh (proxy text) không biết lifecycle ⇒ từ chối.
#[tokio::test]
async fn custom_endpoint_account_rejects_lifecycle() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input(
        "facebook",
        "BEAN_T_FB",
        "https://proxy.example/post",
        "12345",
    )])
    .await;
    let client = client_with_accounts(store, resolver_with("tok"), poster);
    let err = client
        .edit_post(&edit_params(1, "123_456"))
        .await
        .expect_err("endpoint tuỳ chỉnh không nhận lifecycle");
    assert!(matches!(err, PublishError::EditUnsupported { .. }), "{err}");
}

/// Qua tool: `action = delete` không cần `text`, output bọc untrusted.
#[tokio::test]
async fn tool_delete_without_text_works_and_wraps_untrusted() {
    let poster = Arc::new(FakePoster::new(r#"{"success":true}"#));
    let store = store_with(&[social_input("facebook", "BEAN_T_FB", "", "12345")]).await;
    let client = PublishClient::for_tests(&MarketingConfig::default(), poster)
        .with_accounts(store, resolver_with("tok-fb"));
    let tool = marketing_publish(client);

    let dir = tempfile::tempdir().unwrap();
    let untrusted = Arc::new(AtomicBool::new(false));
    let c = ToolCtx::for_project(
        Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap()),
        SessionId::new(1),
        CancellationToken::new(),
        Arc::clone(&untrusted),
    );
    let out = tool
        .call(
            &c,
            serde_json::json!({
                "action": "delete",
                "account_id": 1,
                "post_id": "12345_98765"
            }),
        )
        .await
        .expect("delete qua tool phải chạy được");
    assert!(out.contains("success"), "{out}");
    assert!(out.contains("<untrusted_content>"), "{out}");
}

/// Qua tool: `action = edit` thiếu text ⇒ InvalidArgs; kèm `file_path` ⇒ bị chặn.
#[tokio::test]
async fn tool_edit_requires_text_and_rejects_file_path() {
    let poster = Arc::new(FakePoster::new("{}"));
    let store = store_with(&[social_input("facebook", "BEAN_T_FB", "", "12345")]).await;
    let client = PublishClient::for_tests(&MarketingConfig::default(), poster)
        .with_accounts(store, resolver_with("tok"));
    let tool = marketing_publish(client);
    let dir = tempfile::tempdir().unwrap();
    let c = ToolCtx::for_project(
        Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap()),
        SessionId::new(1),
        CancellationToken::new(),
        Arc::new(AtomicBool::new(false)),
    );

    let err = tool
        .call(
            &c,
            serde_json::json!({
                "action": "edit",
                "account_id": 1,
                "post_id": "123_456",
                "text": "   "
            }),
        )
        .await
        .expect_err("edit thiếu nội dung mới phải bị từ chối");
    assert!(err.to_string().contains("nội dung"), "{err}");

    let err = tool
        .call(
            &c,
            serde_json::json!({
                "action": "delete",
                "account_id": 1,
                "post_id": "123_456",
                "file_path": "clip.mp4"
            }),
        )
        .await
        .expect_err("lifecycle không nhận file");
    assert!(err.to_string().contains("file_path"), "{err}");
}
