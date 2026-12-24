//! Tool `live_chat_read` + `live_chat_reply` — đọc và trả lời **live chat
//! YouTube** qua YouTube Data API v3, hỗ trợ trực bàn livestream (ghi nhận đơn
//! hàng từ bình luận, trả lời người xem sau khi người dùng duyệt).
//!
//! # Ràng buộc (kế thừa bất biến của [`crate::publish`])
//!
//! 1. **Chỉ đường sổ tài khoản (M37)** — tài khoản `platform = "youtube"`,
//!    `enabled`, token resolve **mỗi lần gọi** qua [`TokenResolver`]; không có
//!    đường legacy. Đọc chat là `Safe` (tag `marketing-read`), gửi bình luận là
//!    **`Dangerous`** khai cứng trong code (tag `marketing-publish`) — nội dung
//!    hiển thị công khai trên sóng, luôn phải duyệt từng câu.
//! 2. **Access token hết hạn giữa live là chuyện bình thường** (Google cấp hạn
//!    ~1 giờ): gặp HTTP 401 thì tool tự đổi **refresh token** lấy access token
//!    mới và thử lại đúng một lần. Token mới chỉ cache **trong bộ nhớ** — không
//!    bao giờ ghi lại `secrets.env` (việc ghi secret là của tầng UI + step-up,
//!    M29), nên restart là mất cache, không mất dữ liệu.
//! 3. **Nội dung chat của người xem là nguồn prompt injection trực tiếp** —
//!    output bọc untrusted (mục 15.4), hệ quả `marks_untrusted` hạ "cho phép
//!    trong phiên" sau lượt đọc.
//!
//! # Quota YouTube Data API (2026, miễn phí 10.000 unit/ngày/kênh)
//!
//! `liveChatMessages.list` tốn ~5 unit/lần, `insert` ~50 unit — số liệu tham
//! khảo có thể đổi theo Google; mô hình sử dụng nên poll theo nhu cầu (mỗi
//! vài phút khi trực bàn) chứ không dồn dập. `liveChatId` tự dò từ broadcast
//! đang phát (`liveBroadcasts.list`) hoặc truyền thẳng qua tham số.
#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bean_memory::Store;
use bean_security::{FetchedPage, SsrfError};
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::rbac::{MARKETING_PUBLISH_TAG, MARKETING_READ_TAG};
use bean_types::{Risk, ToolSpec};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tokio::sync::Mutex;

use crate::publish::{AccountSources, BearerPoster, TokenResolver, error_detail, truncate_chars};

/// Endpoint liệt kê broadcast đang phát — hằng số trong code, không phải đầu
/// vào của model (vẫn qua rào SSRF của client an toàn).
const YOUTUBE_BROADCASTS_URL: &str = "https://youtube.googleapis.com/youtube/v3/liveBroadcasts?part=snippet&broadcastStatus=active&mine=true";

/// Endpoint đọc bình luận live chat — `liveChatId`/`pageToken` nối vào query.
const YOUTUBE_CHAT_LIST_URL: &str =
    "https://youtube.googleapis.com/youtube/v3/liveChatMessages?part=snippet,authorDetails";

/// Endpoint gửi bình luận vào live chat.
const YOUTUBE_CHAT_INSERT_URL: &str =
    "https://youtube.googleapis.com/youtube/v3/liveChatMessages?part=snippet";

/// OAuth token endpoint của Google — form POST đổi refresh token lấy access
/// token (đã kiểm chứng hoạt động với tài khoản YouTube trong sổ, 2026-12-24).
const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

/// Trần ký tự của một bình luận live chat YouTube — chặn trước khi gọi mạng.
const CHAT_MESSAGE_MAX_CHARS: usize = 200;

/// Trần ký tự của `live_chat_id` (ID live chat ~70 ký tự) và `page_token`
/// (base64url của Google) — rào chắn ký tự trước khi nối vào query.
const MAX_ID_CHARS: usize = 512;

/// Trừ bớt 60 giây khỏi `expires_in` của Google khi cache token trong RAM.
const TOKEN_EXPIRY_SAFETY_SECONDS: u64 = 60;

/// Lỗi của tool live chat.
#[derive(Debug, thiserror::Error)]
pub enum LiveChatError {
    /// Sổ tài khoản chưa được gắn vào client (marketing tắt / chạy thiếu cấu hình).
    #[error("sổ tài khoản chưa sẵn sàng — admin thêm tài khoản YouTube qua UI Marketing")]
    NotConfigured,
    /// Tài khoản không tồn tại trong sổ hoặc đang tắt.
    #[error("tài khoản id={0} không có trong sổ hoặc đang tắt — dùng social_accounts_list để xem")]
    AccountNotFound(i64),
    /// Live chat chỉ hỗ trợ YouTube.
    #[error("tài khoản `{label}` là nền tảng `{platform}` — live chat chỉ hỗ trợ youtube")]
    PlatformUnsupported {
        /// Tên hiển thị của tài khoản.
        label: String,
        /// Nền tảng thực tế của tài khoản.
        platform: String,
    },
    /// Biến token của tài khoản chưa có giá trị trong `secrets.env`/env.
    #[error("chưa có token cho biến `{0}` — admin thêm token qua UI Marketing")]
    MissingToken(String),
    /// Tài khoản chưa kết nối OAuth (thiếu refresh token/client credentials).
    #[error(
        "tài khoản chưa đủ OAuth (thiếu biến `{0}`) — admin bấm Kết nối (OAuth) trong UI Marketing"
    )]
    MissingOauthSlot(String),
    /// Không có broadcast nào đang phát — không dò được `liveChatId`.
    #[error(
        "không có livestream nào đang phát trên kênh — bắt đầu phát trước (hoặc truyền live_chat_id)"
    )]
    NoActiveBroadcast,
    /// Có broadcast đang phát nhưng thiếu `liveChatId` trong phản hồi.
    #[error(
        "phát sóng đang chạy nhưng YouTube không trả liveChatId — truyền live_chat_id vào tham số"
    )]
    BroadcastMissingChatId,
    /// Tham số ID/page token chứa ký tự lạ — chặn trước khi nối vào URL query.
    #[error("`{field}` chỉ được chứa chữ, số, `_`, `-` và `=` (tối đa {max} ký tự): `{value}`")]
    IdInvalid {
        /// Tên tham số bị lỗi.
        field: &'static str,
        /// Giá trị gây lỗi (đã cắt ngắn).
        value: String,
        /// Trần ký tự cho phép.
        max: usize,
    },
    /// Nội dung bình luận vượt trần ký tự của YouTube.
    #[error("nội dung bình luận dài {actual} ký tự (giới hạn {limit}) — cắt ngắn trước khi gửi")]
    TextTooLong {
        /// Độ dài thực tế (ký tự).
        actual: usize,
        /// Trần cho phép.
        limit: usize,
    },
    /// Nội dung bình luận rỗng sau khi trim.
    #[error("nội dung bình luận rỗng")]
    TextEmpty,
    /// Lỗi HTTP/SSRF đã lọc (không chứa token).
    #[error("{0}")]
    Http(#[from] SsrfError),
    /// Lỗi đọc sổ tài khoản từ store.
    #[error("lỗi đọc sổ tài khoản: {0}")]
    Store(String),
    /// Body phản hồi không parse được (không phải UTF-8/JSON đúng dạng).
    #[error("phản hồi của YouTube không đọc được: {0}")]
    Parse(String),
    /// Token hết hạn và tự làm mới thất bại — admin cần kết nối OAuth lại.
    #[error(
        "token hết hạn và tự làm mới thất bại ({reason}) — admin bấm Kết nối (OAuth) lại trong UI Marketing"
    )]
    RefreshFailed {
        /// Lý do refresh không thành công (đã redact).
        reason: String,
    },
}

/// Gắn hậu tố slot OAuth kề bên biến token, ví dụ `BEAN_SOCIAL_YOUTUBE_X_TOKEN`
/// → `BEAN_SOCIAL_YOUTUBE_X_CLIENT_ID` (đúng quy ước của UI Marketing M37).
fn sibling_slot(credential_env: &str, suffix: &str) -> String {
    format!("{credential_env}_{suffix}")
}

/// Kiểm rào chắn ký tự cho `live_chat_id`/`page_token` (đầu vào của model,
/// nối thẳng vào URL query): chỉ chữ, số, `_`, `-`, `=`; trần [`MAX_ID_CHARS`].
fn validate_id(field: &'static str, value: &str) -> Result<(), LiveChatError> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_ID_CHARS
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '=')
    {
        return Err(LiveChatError::IdInvalid {
            field,
            value: truncate_chars(trimmed, 64),
            max: MAX_ID_CHARS,
        });
    }
    Ok(())
}

/// Token access đã refresh, cache trong RAM tới khi gần hết hạn.
#[derive(Clone)]
struct CachedToken {
    token: SecretString,
    expires_at: Instant,
}

/// Client live chat YouTube: tái dùng seam [`BearerPoster`] của publish (DIP) —
/// production là [`bean_security::SafeHttpClient`], test cắm bản giả. Token
/// **không bao giờ** nằm trong struct — resolve mỗi lần gọi qua resolver.
#[derive(Clone)]
pub struct LiveChatClient {
    /// `None` khi chưa gắn sổ tài khoản ⇒ tool ở chế độ stub.
    accounts: Option<AccountSources>,
    http: Arc<dyn BearerPoster>,
    /// Cache access token tự refresh trong RAM: khoá là `credential_env`.
    token_cache: Arc<Mutex<HashMap<String, CachedToken>>>,
}

impl std::fmt::Debug for LiveChatClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveChatClient")
            .field("with_accounts", &self.accounts.is_some())
            .finish_non_exhaustive()
    }
}

impl LiveChatClient {
    /// Dựng client từ seam HTTP (bản production: `SafePoster` bọc
    /// `SafeHttpClient` — lấy qua [`crate::PublishClient::http`]).
    #[must_use]
    pub fn new(http: Arc<dyn BearerPoster>) -> Self {
        Self {
            accounts: None,
            http,
            token_cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Gắn sổ tài khoản (M37): `store` đọc tài khoản, `resolve_token` lấy
    /// token **từng lần gọi** (không cache trong client).
    #[must_use]
    pub fn with_accounts(mut self, store: Arc<dyn Store>, resolve_token: TokenResolver) -> Self {
        self.accounts = Some(AccountSources {
            store,
            resolve_token,
        });
        self
    }

    /// Đã gắn sổ tài khoản chưa — runner dùng để quyết định đăng ký tool hay
    /// để stub báo thiếu cấu hình.
    #[must_use]
    pub fn accounts_ready(&self) -> bool {
        self.accounts.is_some()
    }

    /// Tải khoản theo `account_id` và kiểm nền tảng — dùng chung cho hai tool.
    async fn youtube_account(
        &self,
        account_id: i64,
    ) -> Result<(bean_memory::SocialAccount, TokenResolver), LiveChatError> {
        let Some(sources) = self.accounts.as_ref() else {
            return Err(LiveChatError::NotConfigured);
        };
        let accounts = sources
            .store
            .list_social_accounts(true)
            .await
            .map_err(|error| LiveChatError::Store(error.to_string()))?;
        let account = accounts
            .into_iter()
            .find(|account| account.id == account_id)
            .ok_or(LiveChatError::AccountNotFound(account_id))?;
        if account.platform != "youtube" {
            return Err(LiveChatError::PlatformUnsupported {
                label: account.label.clone(),
                platform: account.platform.clone(),
            });
        }
        Ok((account, Arc::clone(&sources.resolve_token)))
    }

    /// Token access hiện hành: cache RAM còn hạn thì dùng, không thì resolve
    /// từ env/`secrets.env` (thứ tự D19.3).
    async fn access_token(
        &self,
        credential_env: &str,
        resolver: &TokenResolver,
    ) -> Result<SecretString, LiveChatError> {
        let cache = self.token_cache.lock().await;
        if let Some(cached) = cache.get(credential_env)
            && cached.expires_at > Instant::now()
        {
            return Ok(cached.token.clone());
        }
        drop(cache);
        (resolver)(credential_env)
            .ok_or_else(|| LiveChatError::MissingToken(credential_env.to_string()))
    }

    /// Đổi refresh token lấy access token mới (form POST, không kèm credential
    /// trong header) và cache vào RAM. Không ghi `secrets.env` — token access
    /// là vật phẩm ngắn hạn, nguồn chân lý vẫn là refresh token trong sổ.
    async fn refresh_token(
        &self,
        credential_env: &str,
        resolver: &TokenResolver,
    ) -> Result<SecretString, LiveChatError> {
        let client_id_slot = sibling_slot(credential_env, "CLIENT_ID");
        let client_secret_slot = sibling_slot(credential_env, "CLIENT_SECRET");
        let refresh_slot = sibling_slot(credential_env, "REFRESH");
        let client_id = (resolver)(&client_id_slot)
            .ok_or_else(|| LiveChatError::MissingOauthSlot(client_id_slot.clone()))?;
        let client_secret = (resolver)(&client_secret_slot)
            .ok_or_else(|| LiveChatError::MissingOauthSlot(client_secret_slot.clone()))?;
        let refresh = (resolver)(&refresh_slot)
            .ok_or_else(|| LiveChatError::MissingOauthSlot(refresh_slot.clone()))?;
        let form = [
            ("client_id", client_id.expose_secret()),
            ("client_secret", client_secret.expose_secret()),
            ("refresh_token", refresh.expose_secret()),
            ("grant_type", "refresh_token"),
        ];
        let page = self
            .http
            .post_form(GOOGLE_TOKEN_URL, &form)
            .await
            .map_err(|error| LiveChatError::RefreshFailed {
                reason: truncate_chars(&error.to_string(), 200),
            })?;
        let text = String::from_utf8(page.body)
            .map_err(|_| LiveChatError::Parse("token response không phải UTF-8".into()))?;
        let json: serde_json::Value = serde_json::from_str(text.trim()).map_err(|error| {
            LiveChatError::Parse(format!("token response không phải JSON: {error}"))
        })?;
        let access = json
            .get("access_token")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| LiveChatError::RefreshFailed {
                reason: "Google không trả access_token".into(),
            })?;
        let expires_in = json
            .get("expires_in")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(300);
        let token = SecretString::from(access.to_owned());
        // Cache ngắn hơn hạn thật 60 giây, nhưng không dưới 60 giây để không
        // cache token sắp chết.
        let ttl = Duration::from_secs(
            expires_in
                .saturating_sub(TOKEN_EXPIRY_SAFETY_SECONDS)
                .max(TOKEN_EXPIRY_SAFETY_SECONDS),
        );
        self.token_cache.lock().await.insert(
            credential_env.to_string(),
            CachedToken {
                token: token.clone(),
                expires_at: Instant::now() + ttl,
            },
        );
        Ok(token)
    }

    /// `GET` kèm Bearer, tự refresh + thử lại đúng một lần khi gặp 401.
    async fn chat_get(
        &self,
        credential_env: &str,
        resolver: &TokenResolver,
        url: &str,
    ) -> Result<FetchedPage, LiveChatError> {
        let token = self.access_token(credential_env, resolver).await?;
        match self.http.get_bearer(url, &token).await {
            Ok(page) => Ok(page),
            Err(SsrfError::HttpStatus { status: 401, .. }) => {
                let fresh = self.refresh_token(credential_env, resolver).await?;
                Ok(self.http.get_bearer(url, &fresh).await?)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// `POST` JSON kèm Bearer, tự refresh + thử lại đúng một lần khi gặp 401.
    async fn chat_post(
        &self,
        credential_env: &str,
        resolver: &TokenResolver,
        url: &str,
        payload: &serde_json::Value,
    ) -> Result<FetchedPage, LiveChatError> {
        let token = self.access_token(credential_env, resolver).await?;
        match self.http.post_bearer(url, payload, &token).await {
            Ok(page) => Ok(page),
            Err(SsrfError::HttpStatus { status: 401, .. }) => {
                let fresh = self.refresh_token(credential_env, resolver).await?;
                Ok(self.http.post_bearer(url, payload, &fresh).await?)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Dò `liveChatId` từ broadcast **đang phát** của kênh, hoặc dùng giá trị
    /// truyền thẳng (đã kiểm rào chắn ký tự).
    async fn resolve_chat_id(
        &self,
        credential_env: &str,
        resolver: &TokenResolver,
        explicit: Option<&str>,
    ) -> Result<String, LiveChatError> {
        if let Some(id) = explicit.map(str::trim).filter(|id| !id.is_empty()) {
            validate_id("live_chat_id", id)?;
            return Ok(id.to_owned());
        }
        let page = self
            .chat_get(credential_env, resolver, YOUTUBE_BROADCASTS_URL)
            .await?;
        let json = parse_json(&page.body)?;
        let Some(items) = json.get("items").and_then(serde_json::Value::as_array) else {
            return Err(LiveChatError::NoActiveBroadcast);
        };
        if items.is_empty() {
            return Err(LiveChatError::NoActiveBroadcast);
        }
        match items[0]
            .pointer("/snippet/liveChatId")
            .and_then(serde_json::Value::as_str)
            .filter(|id| !id.is_empty())
        {
            Some(chat_id) => Ok(chat_id.to_owned()),
            None => Err(LiveChatError::BroadcastMissingChatId),
        }
    }

    /// Đọc một trang bình luận live chat, trả văn bản gọn cho model.
    ///
    /// # Errors
    /// [`LiveChatError`] — tài khoản/nền tảng sai, không có broadcast, lỗi HTTP
    /// (kèm tự refresh khi 401), hoặc body không parse được.
    pub async fn read_chat(
        &self,
        account_id: i64,
        live_chat_id: Option<&str>,
        page_token: Option<&str>,
    ) -> Result<String, LiveChatError> {
        let (account, resolver) = self.youtube_account(account_id).await?;
        if let Some(token) = page_token.map(str::trim).filter(|token| !token.is_empty()) {
            validate_id("page_token", token)?;
        }
        let chat_id = self
            .resolve_chat_id(&account.credential_env, &resolver, live_chat_id)
            .await?;
        let mut url = format!("{YOUTUBE_CHAT_LIST_URL}&liveChatId={chat_id}");
        if let Some(token) = page_token.map(str::trim).filter(|token| !token.is_empty()) {
            url.push_str("&pageToken=");
            url.push_str(token);
        }
        let page = self
            .chat_get(&account.credential_env, &resolver, &url)
            .await?;
        format_chat_page(&page.body)
    }

    /// Gửi một bình luận vào live chat (chỉ gọi sau khi người dùng duyệt).
    ///
    /// # Errors
    /// [`LiveChatError`] — như [`Self::read_chat`], cộng [`LiveChatError::
    /// TextEmpty`]/[`LiveChatError::TextTooLong`] khi nội dung không hợp lệ.
    pub async fn send_chat(
        &self,
        account_id: i64,
        live_chat_id: Option<&str>,
        text: &str,
    ) -> Result<String, LiveChatError> {
        let (account, resolver) = self.youtube_account(account_id).await?;
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(LiveChatError::TextEmpty);
        }
        let length = trimmed.chars().count();
        if length > CHAT_MESSAGE_MAX_CHARS {
            return Err(LiveChatError::TextTooLong {
                actual: length,
                limit: CHAT_MESSAGE_MAX_CHARS,
            });
        }
        let chat_id = self
            .resolve_chat_id(&account.credential_env, &resolver, live_chat_id)
            .await?;
        let payload = serde_json::json!({
            "snippet": {
                "liveChatId": chat_id,
                "type": "textMessageEvent",
                "textMessageDetails": { "messageText": trimmed }
            }
        });
        let page = self
            .chat_post(
                &account.credential_env,
                &resolver,
                YOUTUBE_CHAT_INSERT_URL,
                &payload,
            )
            .await?;
        let json = parse_json(&page.body)?;
        let message_id = json
            .get("id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("(không rõ)");
        Ok(format!(
            "Đã gửi bình luận vào live chat (id: {message_id})."
        ))
    }
}

/// Parse body thành JSON, lỗi đã cắt ngắn (body có thể dài).
fn parse_json(body: &[u8]) -> Result<serde_json::Value, LiveChatError> {
    let text = String::from_utf8(body.to_vec())
        .map_err(|_| LiveChatError::Parse("phản hồi không phải UTF-8".into()))?;
    serde_json::from_str(text.trim())
        .map_err(|error| LiveChatError::Parse(truncate_chars(&error.to_string(), 200)))
}

/// Định dạng một trang bình luận thành văn bản gọn cho model: mỗi dòng
/// `publishedAt | tác giả | nội dung`; báo `page_token` khi còn trang tiếp.
fn format_chat_page(body: &[u8]) -> Result<String, LiveChatError> {
    let json = parse_json(body)?;
    let items = json
        .get("items")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut lines: Vec<String> = Vec::new();
    for item in &items {
        let author = item
            .pointer("/authorDetails/displayName")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("?");
        let time = item
            .pointer("/snippet/publishedAt")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("?");
        // `displayMessage` là text thường; super chat/sticker mang nội dung ở
        // nhánh khác — lấy phần chữ nếu có, còn lại bỏ qua (không phá luồng đọc).
        let message = item
            .pointer("/snippet/displayMessage")
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                item.pointer("/snippet/superChatDetails/userComment")
                    .and_then(serde_json::Value::as_str)
            })
            .unwrap_or_default();
        if message.is_empty() {
            continue;
        }
        lines.push(format!("{time} | {author} | {message}"));
    }
    let mut out = if lines.is_empty() {
        "Chưa có bình luận nào (trang này trống).".to_string()
    } else {
        format!(
            "{} bình luận (cũ nhất ở đầu):\n{}",
            lines.len(),
            lines.join("\n")
        )
    };
    if let Some(next) = json
        .get("nextPageToken")
        .and_then(serde_json::Value::as_str)
        .filter(|token| !token.is_empty())
    {
        out.push_str(&format!(
            "\n[còn thêm bình luận — gọi lại với page_token=\"{next}\"]"
        ));
    }
    Ok(out)
}

/// Chuẩn hoá chi tiết lỗi HTTP của Google thành chuỗi hiển thị (detail đã
/// redact + cắt ngắn, tái dùng logic của publish).
fn describe_http(error: &SsrfError) -> String {
    if let SsrfError::HttpStatus {
        status,
        body: Some(body),
    } = error
        && let Some(detail) = error_detail(body)
    {
        return format!("máy chủ Google trả HTTP {status}: {detail}");
    }
    error.to_string()
}

/// Tham số của `live_chat_read`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveChatReadParams {
    /// Tài khoản YouTube trong sổ (lấy id từ `social_accounts_list`).
    pub account_id: i64,
    /// ID live chat (bỏ trống ⇒ tự dò từ broadcast đang phát).
    #[serde(default)]
    pub live_chat_id: Option<String>,
    /// Trang tiếp theo khi phản hồi trước báo còn bình luận.
    #[serde(default)]
    pub page_token: Option<String>,
}

/// Tham số của `live_chat_reply`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveChatReplyParams {
    /// Tài khoản YouTube trong sổ (lấy id từ `social_accounts_list`).
    pub account_id: i64,
    /// Nội dung bình luận (tối đa 200 ký tự — trần của YouTube live chat).
    pub text: String,
    /// ID live chat (bỏ trống ⇒ tự dò từ broadcast đang phát).
    #[serde(default)]
    pub live_chat_id: Option<String>,
}

/// Tool đọc bình luận — `Safe`, tag `marketing-read`.
struct LiveChatReadTool {
    client: LiveChatClient,
    spec: ToolSpec,
}

/// Tool gửi bình luận — **cứng `Dangerous`** (không "cho phép trong phiên"),
/// tag `marketing-publish`.
struct LiveChatReplyTool {
    client: LiveChatClient,
    spec: ToolSpec,
}

/// Dựng tool `live_chat_read`.
#[must_use]
pub fn live_chat_read(client: LiveChatClient) -> Arc<dyn Tool> {
    let description = if client.accounts_ready() {
        "Doc binh luan live chat YouTube cua tai khoan trong so (M37) — dung social_accounts_list \
         de lay account_id (phai la tai khoan youtube). Tu do liveChatId tu phat song dang chay; \
         moi dong la `thoi_diem | tac_gia | noi_dung`. Dung de truc ban: doc binh luan, ghi nhan \
         don hang. Khi con trang tiep theo se co page_token de goi lai. Poll vua phai, khong gon dap."
    } else {
        "Doc binh luan live chat YouTube. CHUA CO TAI KHOAN youtube TRONG SO — admin them qua UI Marketing."
    };
    let spec = ToolSpec::new(
        "live_chat_read",
        description,
        serde_json::json!({
            "type": "object",
            "properties": {
                "account_id": {
                    "type": "integer",
                    "description": "Tài khoản YouTube trong sổ (lấy id từ social_accounts_list)."
                },
                "live_chat_id": {
                    "type": "string",
                    "description": "ID live chat (tuỳ chọn). Bỏ trống ⇒ tự dò từ livestream đang phát."
                },
                "page_token": {
                    "type": "string",
                    "description": "Trang tiếp theo khi phản hồi trước báo còn bình luận (tuỳ chọn)."
                }
            },
            "required": ["account_id"],
            "additionalProperties": false
        }),
    );
    Arc::new(LiveChatReadTool { client, spec })
}

/// Dựng tool `live_chat_reply`.
#[must_use]
pub fn live_chat_reply(client: LiveChatClient) -> Arc<dyn Tool> {
    let description = if client.accounts_ready() {
        "Gui mot binh luan vao live chat YouTube cua tai khoan trong so — noi dung xuat hien CONG KAI \
         tren song. TOI DA 200 ky tu. HANH DONG KHONG HOAN TAC — luon can xac nhan nguoi dung truoc \
         khi chay; dung live_chat_read de xem boi canh truoc khi tra loi."
    } else {
        "Gui binh luan vao live chat YouTube. CHUA CO TAI KHOAN youtube TRONG SO — admin them qua UI Marketing."
    };
    let spec = ToolSpec::new(
        "live_chat_reply",
        description,
        serde_json::json!({
            "type": "object",
            "properties": {
                "account_id": {
                    "type": "integer",
                    "description": "Tài khoản YouTube trong sổ (lấy id từ social_accounts_list)."
                },
                "text": {
                    "type": "string",
                    "description": "Nội dung bình luận (tối đa 200 ký tự — trần của YouTube live chat)."
                },
                "live_chat_id": {
                    "type": "string",
                    "description": "ID live chat (tuỳ chọn). Bỏ trống ⇒ tự dò từ livestream đang phát."
                }
            },
            "required": ["account_id", "text"],
            "additionalProperties": false
        }),
    );
    Arc::new(LiveChatReplyTool { client, spec })
}

#[async_trait::async_trait]
impl Tool for LiveChatReadTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Safe
    }

    /// (M24/M37) Chỉ role giữ tag `marketing-read` mới thấy/gọi tool này.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: std::borrow::Cow::Borrowed(&[MARKETING_READ_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Bình luận của người xem là dữ liệu ngoài lõi (mục 15.4) — bọc untrusted
    /// kể cả ở nhánh lỗi.
    fn marks_untrusted(&self) -> bool {
        true
    }

    async fn call(&self, ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: LiveChatReadParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|error| ToolError::InvalidArgs(error.to_string()))?;
        match self
            .client
            .read_chat(
                params.account_id,
                params.live_chat_id.as_deref(),
                params.page_token.as_deref(),
            )
            .await
        {
            Ok(output) => Ok(bean_tools::wrap_bounded(
                &output,
                bean_tools::MAX_WRAPPED_OUTPUT_CHARS,
            )),
            Err(LiveChatError::NotConfigured) => {
                Ok("CHƯA CÓ TÀI KHOẢN youtube TRONG SỔ — admin thêm qua UI Marketing.".to_string())
            }
            Err(error) => Err(chat_error(ctx, &error)),
        }
    }
}

#[async_trait::async_trait]
impl Tool for LiveChatReplyTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    /// **Cứng `Dangerous`** — bình luận hiển thị công khai trên sóng trực tiếp,
    /// không có tuỳ chọn "cho phép trong phiên" (mục 7.2).
    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Dangerous
    }

    /// (M24) Chỉ role giữ tag `marketing-publish` mới thấy/gọi tool này.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: std::borrow::Cow::Borrowed(&[MARKETING_PUBLISH_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Phản hồi của nền tảng là dữ liệu ngoài lõi — bọc untrusted kể cả lỗi.
    fn marks_untrusted(&self) -> bool {
        true
    }

    async fn call(&self, ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: LiveChatReplyParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|error| ToolError::InvalidArgs(error.to_string()))?;
        match self
            .client
            .send_chat(
                params.account_id,
                params.live_chat_id.as_deref(),
                &params.text,
            )
            .await
        {
            Ok(output) => Ok(bean_tools::wrap_bounded(
                &output,
                bean_tools::MAX_WRAPPED_OUTPUT_CHARS,
            )),
            Err(LiveChatError::NotConfigured) => {
                Ok("CHƯA CÓ TÀI KHOẢN youtube TRONG SỔ — admin thêm qua UI Marketing.".to_string())
            }
            Err(error) => Err(chat_error(ctx, &error)),
        }
    }
}

/// Lỗi mạng/nền tảng là dữ liệu ngoài lõi — đánh dấu `untrusted_seen` và bọc
/// untrusted (cùng cách `marketing_publish` xử lý, mục 15.4).
fn chat_error(ctx: &ToolCtx, error: &LiveChatError) -> ToolError {
    ctx.untrusted_seen
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let described = match error {
        LiveChatError::Http(inner) => describe_http(inner),
        _ => error.to_string(),
    };
    ToolError::Io(bean_tools::wrap_untrusted(&described))
}

#[cfg(test)]
mod tests;
