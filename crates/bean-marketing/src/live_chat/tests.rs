//! Test `live_chat_read`/`live_chat_reply` — bản giả HTTP thay wiremock (SSRF
//! chặn loopback có chủ ý, xem `BearerPoster`). Trọng tâm: tự refresh khi 401,
//! rào chắn đầu vào của model, và risk/access của hai tool.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex as StdMutex};

use bean_memory::traits::SocialStore as _;
use bean_memory::{MemoryStore, NewSocialAccount, Store};
use bean_security::{CapWorkspace, FetchedPage, SsrfError};
use bean_tools::ToolCtx;
use bean_types::{Risk, SessionId};
use secrecy::{ExposeSecret, SecretString};
use tokio_util::sync::CancellationToken;

use super::{
    GOOGLE_TOKEN_URL, LiveChatClient, LiveChatError, YOUTUBE_BROADCASTS_URL, live_chat_read,
    live_chat_reply,
};
use crate::publish::{BearerPoster, TokenResolver};

// ---------------------------------------------------------------- fake HTTP //

#[derive(Default)]
struct FakeState {
    /// Kịch bản GET theo thứ tự: `Ok(body)` hoặc `Err(status)`.
    get_script: VecDeque<Result<String, u16>>,
    get_urls: Vec<String>,
    get_tokens: Vec<String>,
    posted: Vec<(String, serde_json::Value)>,
    forms: Vec<(String, Vec<(String, String)>)>,
    /// Form POST thất bại với status này (mặc định: thành công).
    form_fail_status: Option<u16>,
}

struct FakeHttp {
    state: StdMutex<FakeState>,
}

impl FakeHttp {
    fn new(script: &[Result<String, u16>]) -> Self {
        Self {
            state: StdMutex::new(FakeState {
                get_script: script.iter().cloned().collect(),
                ..FakeState::default()
            }),
        }
    }

    fn with(self, form_fail_status: u16) -> Self {
        self.state.lock().unwrap().form_fail_status = Some(form_fail_status);
        self
    }
}

#[async_trait::async_trait]
impl BearerPoster for FakeHttp {
    async fn post_bearer(
        &self,
        url: &str,
        payload: &serde_json::Value,
        _token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        self.state
            .lock()
            .unwrap()
            .posted
            .push((url.to_string(), payload.clone()));
        Ok(FetchedPage {
            url: url.to_string(),
            content_type: None,
            body: br#"{"id":"msg-1"}"#.to_vec(),
        })
    }

    async fn get_bearer(&self, url: &str, token: &SecretString) -> Result<FetchedPage, SsrfError> {
        let mut state = self.state.lock().unwrap();
        state.get_urls.push(url.to_string());
        state.get_tokens.push(token.expose_secret().to_string());
        match state.get_script.pop_front() {
            Some(Ok(body)) => Ok(FetchedPage {
                url: url.to_string(),
                content_type: None,
                body: body.into_bytes(),
            }),
            Some(Err(status)) => Err(SsrfError::HttpStatus {
                status,
                body: Some(r#"{"error":{"message":"denied"}}"#.to_string()),
            }),
            None => Ok(FetchedPage {
                url: url.to_string(),
                content_type: None,
                body: br#"{"items":[]}"#.to_vec(),
            }),
        }
    }

    async fn post_form(&self, url: &str, form: &[(&str, &str)]) -> Result<FetchedPage, SsrfError> {
        let mut state = self.state.lock().unwrap();
        state.forms.push((
            url.to_string(),
            form.iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect(),
        ));
        if let Some(status) = state.form_fail_status {
            return Err(SsrfError::HttpStatus {
                status,
                body: Some(r#"{"error":"invalid_grant"}"#.to_string()),
            });
        }
        Ok(FetchedPage {
            url: url.to_string(),
            content_type: None,
            body: br#"{"access_token":"fresh-token","expires_in":3600}"#.to_vec(),
        })
    }
}

// ------------------------------------------------------------------ helpers //

const BROADCAST_JSON: &str = r#"{"items":[{"id":"vid-1","snippet":{"liveChatId":"chat-123"}}]}"#;
const MESSAGES_JSON: &str = r#"{"items":[
        {"snippet":{"publishedAt":"2026-12-25T02:00:00Z","displayMessage":"chot don 2 hop"},
         "authorDetails":{"displayName":"An"}},
        {"snippet":{"publishedAt":"2026-12-25T02:01:00Z","displayMessage":"gui 0912"},
         "authorDetails":{"displayName":"Binh"}}],
        "nextPageToken":"NEXTP"}"#;

/// Resolver đúng quy ước slot của UI Marketing: `_TOKEN`/`_CLIENT_ID`/
/// `_CLIENT_SECRET`/`_REFRESH`. `with_token = false` ⇒ thiếu token.
fn resolver(with_token: bool) -> TokenResolver {
    Arc::new(move |name: &str| {
        if name.ends_with("_TOKEN") {
            with_token.then(|| SecretString::from("tok".to_string()))
        } else if name.ends_with("_CLIENT_ID") {
            Some(SecretString::from("cid".to_string()))
        } else if name.ends_with("_CLIENT_SECRET") {
            Some(SecretString::from("csec".to_string()))
        } else if name.ends_with("_REFRESH") {
            Some(SecretString::from("ref".to_string()))
        } else {
            None
        }
    })
}

async fn youtube_store() -> Arc<dyn Store> {
    let store = MemoryStore::new();
    store
        .create_social_account(&NewSocialAccount {
            platform: "youtube".into(),
            label: "Kênh chính".into(),
            handle: "@bean".into(),
            credential_env: "BEAN_SOCIAL_YOUTUBE_TEST_TOKEN".into(),
            endpoint: String::new(),
            notes: String::new(),
        })
        .await
        .unwrap();
    Arc::new(store)
}

async fn x_store() -> Arc<dyn Store> {
    let store = MemoryStore::new();
    store
        .create_social_account(&NewSocialAccount {
            platform: "x".into(),
            label: "X chính".into(),
            handle: "@bean".into(),
            credential_env: "BEAN_SOCIAL_X_TEST_TOKEN".into(),
            endpoint: String::new(),
            notes: String::new(),
        })
        .await
        .unwrap();
    Arc::new(store)
}

fn client(store: Arc<dyn Store>, http: Arc<FakeHttp>) -> LiveChatClient {
    LiveChatClient::new(http).with_accounts(store, resolver(true))
}

fn ctx() -> ToolCtx {
    // `CapWorkspace` giữ đường dẫn sống sót qua `keep()` — tool live chat
    // không đụng workspace, chỉ cần một Dir hợp lệ cho `ToolCtx`.
    let dir = tempfile::tempdir().unwrap();
    ToolCtx::for_project(
        Arc::new(CapWorkspace::open(dir.keep()).unwrap()),
        SessionId::new(1),
        CancellationToken::new(),
        Arc::new(AtomicBool::new(false)),
    )
}

// ------------------------------------------------------------------- tests //

#[tokio::test]
async fn read_auto_detects_broadcast_and_formats_messages() {
    let http = Arc::new(FakeHttp::new(&[
        Ok(BROADCAST_JSON.to_string()),
        Ok(MESSAGES_JSON.to_string()),
    ]));
    let client = client(youtube_store().await, Arc::clone(&http));
    let output = client.read_chat(1, None, None).await.unwrap();
    assert!(output.contains("2 bình luận"), "output: {output}");
    assert!(output.contains("An | chot don 2 hop"), "output: {output}");
    assert!(output.contains("Binh | gui 0912"), "output: {output}");
    assert!(output.contains("page_token=\"NEXTP\""), "output: {output}");
    let state = http.state.lock().unwrap();
    assert_eq!(state.get_urls[0], YOUTUBE_BROADCASTS_URL);
    assert!(state.get_urls[1].contains("liveChatId=chat-123"));
}

#[tokio::test]
async fn read_retries_once_after_401_with_refreshed_token() {
    let http = Arc::new(FakeHttp::new(&[Err(401), Ok(MESSAGES_JSON.to_string())]));
    let client = client(youtube_store().await, Arc::clone(&http));
    let output = client
        .read_chat(1, Some("chat-123"), Some("PT1"))
        .await
        .unwrap();
    assert!(output.contains("Binh"), "output: {output}");
    let state = http.state.lock().unwrap();
    // GET thứ nhất dùng token cũ (401), GET thứ hai dùng token mới refresh.
    assert_eq!(state.get_tokens, vec!["tok", "fresh-token"]);
    assert_eq!(state.get_urls.len(), 2);
    assert!(state.get_urls[1].contains("pageToken=PT1"));
    assert_eq!(state.forms.len(), 1);
    let (url, form) = &state.forms[0];
    assert_eq!(url, GOOGLE_TOKEN_URL);
    assert!(form.contains(&("grant_type".to_string(), "refresh_token".to_string())));
    assert!(form.contains(&("client_id".to_string(), "cid".to_string())));
    assert!(form.contains(&("refresh_token".to_string(), "ref".to_string())));
    // Token mới chỉ cache trong RAM — không bao giờ ghi xuống slot nào.
    assert!(!form.iter().any(|(name, _)| name == "access_token"));
}

#[tokio::test]
async fn read_surfaces_clear_error_when_refresh_fails() {
    let http = Arc::new(FakeHttp::new(&[Err(401), Ok(MESSAGES_JSON.to_string())]).with(400));
    let client = client(youtube_store().await, http);
    let error = client
        .read_chat(1, Some("chat-123"), None)
        .await
        .unwrap_err();
    let message = error.to_string();
    assert!(
        matches!(error, LiveChatError::RefreshFailed { .. }),
        "message: {message}"
    );
    assert!(message.contains("Kết nối (OAuth)"), "message: {message}");
}

#[tokio::test]
async fn read_requires_token_slot() {
    let http = Arc::new(FakeHttp::new(&[]));
    let store = youtube_store().await;
    let client = LiveChatClient::new(http).with_accounts(store, resolver(false));
    let error = client.read_chat(1, None, None).await.unwrap_err();
    assert!(matches!(error, LiveChatError::MissingToken(_)), "{error}");
}

#[tokio::test]
async fn read_rejects_non_youtube_account() {
    let http = Arc::new(FakeHttp::new(&[]));
    let client = client(x_store().await, Arc::clone(&http));
    let error = client.read_chat(1, None, None).await.unwrap_err();
    assert!(
        matches!(error, LiveChatError::PlatformUnsupported { ref platform, .. } if platform == "x"),
        "{error}"
    );
    // Không gọi mạng khi tài khoản sai nền tảng.
    assert!(http.state.lock().unwrap().get_urls.is_empty());
}

#[tokio::test]
async fn read_rejects_broadcast_without_live_chat_id() {
    let http = Arc::new(FakeHttp::new(&[Ok(
        r#"{"items":[{"id":"vid-1","snippet":{}}]}"#.to_string(),
    )]));
    let client = client(youtube_store().await, http);
    let error = client.read_chat(1, None, None).await.unwrap_err();
    assert!(
        matches!(error, LiveChatError::BroadcastMissingChatId),
        "{error}"
    );
}

#[tokio::test]
async fn read_reports_no_active_broadcast() {
    let http = Arc::new(FakeHttp::new(&[Ok(r#"{"items":[]}"#.to_string())]));
    let client = client(youtube_store().await, http);
    let error = client.read_chat(1, None, None).await.unwrap_err();
    assert!(matches!(error, LiveChatError::NoActiveBroadcast), "{error}");
}

#[tokio::test]
async fn read_rejects_invalid_live_chat_id_and_page_token() {
    let http = Arc::new(FakeHttp::new(&[Ok(BROADCAST_JSON.to_string())]));
    let client = client(youtube_store().await, Arc::clone(&http));
    let error = client
        .read_chat(1, Some("chat&id=1"), None)
        .await
        .unwrap_err();
    assert!(
        matches!(
            error,
            LiveChatError::IdInvalid {
                field: "live_chat_id",
                ..
            }
        ),
        "{error}"
    );
    let error = client
        .read_chat(1, Some("chat-123"), Some("token;drop"))
        .await
        .unwrap_err();
    assert!(
        matches!(
            error,
            LiveChatError::IdInvalid {
                field: "page_token",
                ..
            }
        ),
        "{error}"
    );
    assert!(http.state.lock().unwrap().get_urls.is_empty());
}

#[tokio::test]
async fn reply_rejects_text_over_200_chars() {
    let http = Arc::new(FakeHttp::new(&[]));
    let client = client(youtube_store().await, Arc::clone(&http));
    let long = "a".repeat(201);
    let error = client.send_chat(1, None, &long).await.unwrap_err();
    assert!(
        matches!(
            error,
            LiveChatError::TextTooLong {
                actual: 201,
                limit: 200
            }
        ),
        "{error}"
    );
    let error = client.send_chat(1, None, "   ").await.unwrap_err();
    assert!(matches!(error, LiveChatError::TextEmpty), "{error}");
    assert!(http.state.lock().unwrap().posted.is_empty());
}

#[tokio::test]
async fn reply_posts_text_message_event() {
    let http = Arc::new(FakeHttp::new(&[Ok(BROADCAST_JSON.to_string())]));
    let client = client(youtube_store().await, http.clone());
    let output = client
        .send_chat(1, None, "  đã ghi nhận đơn của bạn nhé  ")
        .await
        .unwrap();
    assert!(output.contains("Đã gửi bình luận"), "output: {output}");
    let state = http.state.lock().unwrap();
    assert_eq!(state.posted.len(), 1);
    let (url, payload) = &state.posted[0];
    assert!(url.contains("liveChatMessages"), "url: {url}");
    assert_eq!(
        payload.pointer("/snippet/liveChatId"),
        Some(&serde_json::json!("chat-123"))
    );
    assert_eq!(
        payload.pointer("/snippet/type"),
        Some(&serde_json::json!("textMessageEvent"))
    );
    assert_eq!(
        payload.pointer("/snippet/textMessageDetails/messageText"),
        Some(&serde_json::json!("đã ghi nhận đơn của bạn nhé"))
    );
}

// ------------------------------------------------------------ tool vỏ ngoài //

#[test]
fn read_tool_is_safe_and_marketing_read() {
    let client = LiveChatClient::new(Arc::new(FakeHttp::new(&[])));
    let tool = live_chat_read(client);
    assert_eq!(tool.risk(&serde_json::json!({})), Risk::Safe);
    assert_eq!(tool.access().required_tags.to_vec(), ["marketing-read"]);
    assert!(tool.marks_untrusted());
}

#[test]
fn reply_tool_is_dangerous_and_marketing_publish() {
    let client = LiveChatClient::new(Arc::new(FakeHttp::new(&[])));
    let tool = live_chat_reply(client);
    assert_eq!(tool.risk(&serde_json::json!({})), Risk::Dangerous);
    assert_eq!(tool.access().required_tags.to_vec(), ["marketing-publish"]);
    assert!(tool.marks_untrusted());
}

#[tokio::test]
async fn tools_report_stub_when_no_accounts() {
    let http = Arc::new(FakeHttp::new(&[]));
    let client = LiveChatClient::new(http);
    assert!(!client.accounts_ready());
    let read = live_chat_read(client.clone());
    let output = read
        .call(&ctx(), serde_json::json!({"account_id": 1}))
        .await
        .unwrap();
    assert!(output.contains("CHƯA CÓ TÀI KHOẢN"), "output: {output}");
    let reply = live_chat_reply(client);
    let output = reply
        .call(
            &ctx(),
            serde_json::json!({"account_id": 1, "text": "xin chao"}),
        )
        .await
        .unwrap();
    assert!(output.contains("CHƯA CÓ TÀI KHOẢN"), "output: {output}");
}

#[tokio::test]
async fn tools_reject_unknown_params() {
    let http = Arc::new(FakeHttp::new(&[]));
    let client = LiveChatClient::new(http).with_accounts(youtube_store().await, resolver(true));
    let read = live_chat_read(client);
    let error = read
        .call(
            &ctx(),
            serde_json::json!({"account_id": 1, "bo_nhay": true}),
        )
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("tham số không hợp lệ"),
        "{error}"
    );
}
