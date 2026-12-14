//! Tool `marketing_publish` — đăng nội dung thật ra nền tảng (M24, M37).
//!
//! # Ba bất biến, tầng ngoài phải đúng trước
//!
//! 1. **Luôn `Dangerous`, khai cứng trong code** — không đọc mức rủi ro từ cấu hình.
//!    `Policy::decide` trả `allow_in_session = false` cho mức này (mục 7.2), nên không có
//!    "cho phép trong phiên" dù cấu hình có gì. Đăng bài là hành động **không hoàn tác**:
//!    xoá bài cũ không xoá được hậu quả (đã gửi đi, đã được thấy).
//! 2. **Chỉ khi đã cấu hình đủ** mới gọi mạng; thiếu endpoint/credential ⇒ chế độ stub
//!    trả thông báo rõ, tuyệt đối không gửi gì đi (như M22a).
//! 3. **Credential riêng** — `Config::validate_marketing` từ chối trùng với key LLM /
//!    search / Telegram, vì quyền "chỉ post" phải là credential riêng (D15.3).
//!
//! # Hai đường publish (M37)
//!
//! * `account_id = None` — đường **legacy** M24: endpoint + key từ `[marketing]`
//!   trong `bean.toml`, resolve lúc khởi động.
//! * `account_id = Some(id)` — đường **sổ tài khoản**: tài khoản lấy từ store
//!   (`social_accounts`), token resolve **lúc gọi tool** qua [`SecretStore`] —
//!   không cache vào struct — để token thêm qua UI sau khi bean start vẫn thấy
//!   được ngay. Đích đăng: `account.endpoint` > preset nền tảng (X, Facebook) >
//!   lỗi rõ ràng (TikTok/YouTube không có API thuần văn bản ⇒ phải đặt endpoint).

use std::borrow::Cow;
use std::sync::Arc;

use bean_memory::{SocialAccount, Store};
use bean_security::{FetchedPage, SafeHttpClient, SsrfError, redact_text_secrets};
use bean_tools::{Tool, ToolAccess, ToolCtx, ToolError};
use bean_types::config::{MARKETING_PUBLISH_TAG, MarketingConfig};
use bean_types::{Risk, ToolSpec};
use schemars::JsonSchema;
use secrecy::SecretString;
use serde::Deserialize;

/// Tham số của `marketing_publish`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MarketingPublishParams {
    /// Nội dung cần đăng (văn bản thuần).
    pub text: String,
    /// Tiêu đề/bài viết, tuỳ nền tảng (bỏ trống nếu không dùng).
    #[serde(default)]
    pub title: Option<String>,
    /// Đăng theo một tài khoản trong sổ (m37). Bỏ trống ⇒ dùng cấu hình
    /// `[marketing]` toàn cục. Chỉ tài khoản **đang bật** mới đăng được.
    #[serde(default)]
    pub account_id: Option<i64>,
}

/// Trần độ dài nội dung đăng (ký tự) — nhiều nền tảng chặn bài quá dài.
const MAX_TEXT_CHARS: usize = 3_000;

/// Lỗi khi đăng nội dung.
#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    /// Chưa cấu hình endpoint/credential — tool ở **chế độ stub**, không gọi mạng.
    #[error("chưa cấu hình [marketing].base_url hoặc biến credential")]
    NotConfigured,
    /// Tài khoản không tồn tại trong sổ hoặc đang tắt.
    #[error("tài khoản id={0} không có trong sổ hoặc đang tắt — dùng social_accounts_list để xem")]
    AccountNotFound(i64),
    /// Biến token của tài khoản chưa có giá trị trong `secrets.env`/env.
    #[error("chưa có token cho biến `{0}` — admin thêm token qua UI Marketing")]
    MissingToken(String),
    /// Tài khoản Facebook thiếu handle/id trang cho Graph API.
    #[error("tài khoản facebook cần handle hoặc ID trang — sửa tài khoản trong UI Marketing")]
    MissingHandle,
    /// Nền tảng không có API thuần văn bản sẵn (TikTok, YouTube) và chưa đặt endpoint.
    #[error(
        "nền tảng `{platform}` không có API thuần văn bản sẵn — hãy đặt đích đăng riêng cho tài khoản (proxy/Zapier nhận POST JSON)"
    )]
    NoEndpoint {
        /// Nền tảng thiếu đích đăng.
        platform: String,
    },
    /// Lỗi HTTP/SSRF đã lọc (không chứa token).
    #[error("{0}")]
    Http(#[from] SsrfError),
    /// Nền tảng trả HTTP kèm chi tiết (problem+json của X, Graph API của
    /// Facebook) — chi tiết đã redact và cắt ngắn để admin biết lý do bài bị từ chối.
    #[error("máy chủ trả HTTP {status}: {detail}")]
    HttpStatus {
        /// Mã trạng thái HTTP.
        status: u16,
        /// Chi tiết lỗi từ nền tảng (đã redact, tối đa [`MAX_ERROR_DETAIL_CHARS`] ký tự).
        detail: String,
    },
    /// Response không phải UTF-8.
    #[error("response publish không phải UTF-8")]
    NotUtf8,
    /// Lỗi đọc sổ tài khoản từ store.
    #[error("lỗi đọc sổ tài khoản: {0}")]
    Store(String),
}

impl PublishError {
    /// Chuỗi ghi vào trường `error` của bài đăng: `[mã] thông báo`. Mã ngắn,
    /// ổn định để UI hiển thị thay thông báo dài (ví dụ `http_403`,
    /// `missing_token`) — hợp đồng hiển thị giữa bean-marketing và UI, UI rút
    /// mã bằng tiền tố `[...]` chứ không parse văn bản tự do.
    pub fn tagged(&self) -> String {
        format!("[{}] {}", self.code(), self)
    }

    /// Mã lỗi ngắn, ổn định (xem [`PublishError::tagged`]).
    fn code(&self) -> Cow<'_, str> {
        match self {
            Self::NotConfigured => Cow::Borrowed("not_configured"),
            Self::AccountNotFound(_) => Cow::Borrowed("account_not_found"),
            Self::MissingToken(_) => Cow::Borrowed("missing_token"),
            Self::MissingHandle => Cow::Borrowed("missing_handle"),
            Self::NoEndpoint { .. } => Cow::Borrowed("no_endpoint"),
            Self::Http(_) => Cow::Borrowed("http_error"),
            Self::HttpStatus { status, .. } => Cow::Owned(format!("http_{status}")),
            Self::NotUtf8 => Cow::Borrowed("not_utf8"),
            Self::Store(_) => Cow::Borrowed("store_error"),
        }
    }
}

/// Thông báo khi chưa cấu hình — nói rõ **chưa có gì được đăng**.
const STUB_NOTICE: &str = "\
CHƯA CẤU HÌNH: chưa có gì được đăng cả. Có hai cách: (1) đặt [marketing].base_url và \
biến môi trường [marketing].api_key_env trong bean.toml, hoặc (2) nhờ admin thêm tài \
khoạn vào sổ tài khoản mạng xã hội (UI Marketing) rồi dùng account_id.";

/// Trần ký tự của chi tiết lỗi nhúng vào [`PublishError::HttpStatus`] — chi tiết
/// chỉ để người đọc, trần này giữ bản ghi `post.error` gọn trong bảng.
const MAX_ERROR_DETAIL_CHARS: usize = 300;

/// Chuyển lỗi HTTP của client an toàn thành [`PublishError`]: khi nền tảng trả
/// kèm body lỗi (problem+json của X, Graph API của Facebook) thì tách chi tiết
/// để hiện ra cho người dùng; còn lại giữ nguyên [`PublishError::Http`].
fn describe_publish_http(error: SsrfError) -> PublishError {
    if let SsrfError::HttpStatus {
        status,
        body: Some(body),
    } = &error
        && let Some(detail) = error_detail(body)
    {
        return PublishError::HttpStatus {
            status: *status,
            detail,
        };
    }
    PublishError::Http(error)
}

/// Trích chi tiết lỗi từ body phản hồi của nền tảng: problem+json (`detail` →
/// `title`), Graph API (`error.message`), mảng lỗi v1.1 (`errors[0].message`),
/// hoặc chuỗi thô đọc được. Chuỗi kết quả đã redact token-shaped text và nén
/// khoảng trắng. JSON không có trường lỗi quen thuộc ⇒ `None` (không đoán mò).
fn error_detail(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }
    let raw = match serde_json::from_str::<serde_json::Value>(trimmed) {
        Ok(value) => json_error_detail(&value)?,
        Err(_) => trimmed.to_string(),
    };
    let compact = redact_text_secrets(&raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if compact.is_empty() {
        None
    } else {
        Some(truncate_chars(&compact, MAX_ERROR_DETAIL_CHARS))
    }
}

/// Lấy trường lỗi quen thuộc từ JSON của nền tảng; `None` khi không nhận dạng được.
fn json_error_detail(value: &serde_json::Value) -> Option<String> {
    value
        .get("detail")
        .and_then(serde_json::Value::as_str)
        .or_else(|| value.get("title").and_then(serde_json::Value::as_str))
        .or_else(|| {
            value
                .pointer("/error/message")
                .and_then(serde_json::Value::as_str)
        })
        .or_else(|| {
            value
                .pointer("/errors/0/message")
                .and_then(serde_json::Value::as_str)
        })
        .map(str::to_owned)
        .filter(|text| !text.trim().is_empty())
}

/// Cắt chuỗi ở ranh giới ký tự UTF-8, thêm `…` khi bị cắt.
fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    format!("{cut}…")
}

/// Preset đích đăng cho nền tảng có API thuần văn bản: `(URL, trường nội dung)`.
/// Nền tảng không có preset (`tiktok`, `youtube`…) vẫn có thể dùng `account.endpoint`
/// (proxy/Zapier) thay vì preset.
fn platform_preset(platform: &str, handle: &str) -> Result<(String, String), PublishError> {
    match platform {
        "x" => Ok(("https://api.x.com/2/tweets".into(), "text".into())),
        "facebook" => {
            if handle.trim().is_empty() {
                Err(PublishError::MissingHandle)
            } else {
                Ok((
                    format!("https://graph.facebook.com/v21.0/{}/feed", handle.trim()),
                    "message".into(),
                ))
            }
        }
        "tiktok" => Ok((
            "https://open.tiktokapis.com/v2/post/publish/video/init/".into(),
            "text".into(),
        )),
        "youtube" => Ok((
            "https://youtube.googleapis.com/youtube/v3/videos".into(),
            "text".into(),
        )),
        other => Err(PublishError::NoEndpoint {
            platform: other.to_string(),
        }),
    }
}

/// Resolve token của một biến secret **tại thời điểm gọi**: ưu tiên biến môi
/// trường tiến trình, sau đó `secrets.env` (thứ tự D19.3). Bean-marketing phụ
/// thuộc vào **abstraction này** chứ không vào kho secret cụ thể (DIP) — runner
/// (crate `bean`) cắm cách đọc của mình vào.
pub type TokenResolver = Arc<dyn Fn(&str) -> Option<SecretString> + Send + Sync>;

/// Điểm cắm HTTP cho publish (DIP): production cắm [`SafeHttpClient`], test tích hợp
/// cắm bản giả. Cần seam này vì SSRF của client thật **chủ ý** chặn loopback —
/// wiremock không thể đứng sau đường HTTP thật (đó là đúng thiết kế, mục 15.5).
#[async_trait::async_trait]
pub trait BearerPoster: Send + Sync {
    /// `POST` JSON kèm `Authorization: Bearer`, trả nguyên trang phản hồi.
    ///
    /// # Errors
    /// Tuỳ cài đặt — bản production trả [`SsrfError`] (URL/SSRF/HTTP/timeout).
    async fn post_bearer(
        &self,
        url: &str,
        payload: &serde_json::Value,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError>;
}

/// Bản production: ủy thác toàn bộ cho [`SafeHttpClient`] — mọi bảo đảm SSRF
/// (validate URL, resolver lọc IP, redirect kiểm lại từng bước, body giới hạn) giữ nguyên.
struct SafePoster(SafeHttpClient);

#[async_trait::async_trait]
impl BearerPoster for SafePoster {
    async fn post_bearer(
        &self,
        url: &str,
        payload: &serde_json::Value,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        self.0.post_bearer(url, payload, token).await
    }
}

/// Client đăng nội dung: `POST` JSON kèm `Authorization: Bearer`.
///
/// Hai nguồn đích: cấu hình toàn cục (legacy) hoặc sổ tài khoản (M37). Token của
/// tài khoản **không bao giờ** nằm trong struct này — resolve mỗi lần gọi.
#[derive(Clone)]
pub struct PublishClient {
    // Đường legacy (account_id = None).
    base_url: Option<String>,
    text_field: String,
    key: Option<SecretString>,
    /// `None` khi chưa đủ cấu hình ⇒ không dựng client, không gọi mạng.
    http: Option<Arc<dyn BearerPoster>>,
    // Đường sổ tài khoản (M37) — `None` khi runner không inject (test cũ).
    accounts: Option<AccountSources>,
}

/// Nguồn dữ liệu cho đường sổ tài khoản: store đọc tài khoản, resolver lấy token
/// **mỗi lần gọi** (không cache — token thêm qua UI sau khi start phải thấy).
#[derive(Clone)]
struct AccountSources {
    store: Arc<dyn Store>,
    resolve_token: TokenResolver,
}

impl std::fmt::Debug for PublishClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Không in key, cũng không in endpoint đầy đủ (có thể chứa id tài khoản).
        f.debug_struct("PublishClient")
            .field("configured", &self.is_configured())
            .field("with_accounts", &self.accounts.is_some())
            .finish_non_exhaustive()
    }
}

impl PublishClient {
    /// Dựng client từ cấu hình + credential đã đọc từ biến môi trường (đường legacy).
    #[must_use]
    pub fn new(config: &MarketingConfig, key: Option<SecretString>) -> Self {
        let base_url = config
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(str::to_owned);
        let text_field = config.text_field.trim().to_string();
        // HTTP client dựng sẵn cho **cả hai** đường (legacy và sổ tài khoản): sổ có
        // tài khoản thì base_url legacy có thể chưa có. Lỗi dựng client không làm
        // hỏng lúc khởi động — tool sẽ báo chưa cấu hình.
        let http = match SafeHttpClient::new() {
            Ok(client) => Some(Arc::new(SafePoster(client)) as Arc<dyn BearerPoster>),
            Err(error) => {
                tracing::warn!(%error, "không dựng được HTTP client cho marketing; tool sẽ chạy ở chế độ stub");
                None
            }
        };
        Self {
            base_url,
            text_field,
            key,
            http,
            accounts: None,
        }
    }

    /// Cắm poster tuỳ ý — **chỉ dành cho test tích hợp**: seam HTTP thay cho
    /// wiremock (bị SSRF chặn, xem [`BearerPoster`]). Phần còn lại giống [`Self::new`].
    #[must_use]
    pub fn for_tests(config: &MarketingConfig, poster: Arc<dyn BearerPoster>) -> Self {
        let mut client = Self::new(config, None);
        client.http = Some(poster);
        client
    }

    /// Mở đường publish theo sổ tài khoản (M37): `store` đọc tài khoản,
    /// `resolve_token` lấy token **từng lần gọi** (không cache).
    #[must_use]
    pub fn with_accounts(mut self, store: Arc<dyn Store>, resolve_token: TokenResolver) -> Self {
        self.accounts = Some(AccountSources {
            store,
            resolve_token,
        });
        self
    }

    /// Đã có đường đăng thật nào chưa: legacy đủ cấu hình, hoặc sổ tài khoản
    /// đã được gắn (tài khoản thêm sau cũng tính — token resolve lúc gọi).
    #[must_use]
    pub fn is_configured(&self) -> bool {
        let legacy = self.base_url.is_some() && self.key.is_some() && self.http.is_some();
        legacy || self.accounts.is_some()
    }

    /// Đăng nội dung; trả phản hồi của nền tảng để model biết đã thành công hay chưa.
    ///
    /// # Errors
    /// [`PublishError`] — chưa cấu hình, tài khoản không hợp lệ, lỗi HTTP/SSRF,
    /// hoặc body không phải UTF-8.
    pub async fn publish(&self, params: &MarketingPublishParams) -> Result<String, PublishError> {
        match params.account_id {
            None => self.publish_legacy(params).await,
            Some(id) => self.publish_account(id, params).await,
        }
    }

    /// Đường legacy M24: endpoint + key từ cấu hình toàn cục.
    async fn publish_legacy(
        &self,
        params: &MarketingPublishParams,
    ) -> Result<String, PublishError> {
        let (Some(http), Some(key)) = (self.http.as_ref(), self.key.as_ref()) else {
            return Err(PublishError::NotConfigured);
        };
        let url = self.base_url.as_deref().unwrap_or_default();
        let body = self.build_body(&self.text_field, params);
        let page = http
            .post_bearer(url, &body, key)
            .await
            .map_err(describe_publish_http)?;
        String::from_utf8(page.body).map_err(|_| PublishError::NotUtf8)
    }

    /// Đường M37: tài khoản từ sổ, token resolve lúc gọi, đích theo preset/endpoint.
    async fn publish_account(
        &self,
        id: i64,
        params: &MarketingPublishParams,
    ) -> Result<String, PublishError> {
        let Some(sources) = self.accounts.as_ref() else {
            return Err(PublishError::NotConfigured);
        };
        // Chỉ tài khoản đang bật — tắt là admin chủ ý rút kênh đăng.
        let accounts = sources
            .store
            .list_social_accounts(true)
            .await
            .map_err(|error| PublishError::Store(error.to_string()))?;
        let account: SocialAccount = accounts
            .into_iter()
            .find(|account| account.id == id)
            .ok_or(PublishError::AccountNotFound(id))?;

        let (url, field) = if account.endpoint.trim().is_empty() {
            platform_preset(&account.platform, &account.handle)?
        } else {
            (account.endpoint.trim().to_string(), self.text_field.clone())
        };

        // Token resolve MỖI LẦN GỌI: token thêm/sửa qua UI sau khi bean start
        // phải được thấy ngay, không cache trong struct.
        let token = (sources.resolve_token)(&account.credential_env)
            .ok_or_else(|| PublishError::MissingToken(account.credential_env.clone()))?;

        let Some(http) = self.http.as_ref() else {
            // Client dựng thất bại lúc khởi động (đã warn) — không thể đăng.
            return Err(PublishError::NotConfigured);
        };
        let body = self.build_body(&field, params);
        let page = http
            .post_bearer(&url, &body, &token)
            .await
            .map_err(describe_publish_http)?;
        String::from_utf8(page.body).map_err(|_| PublishError::NotUtf8)
    }

    /// Body JSON chung cho cả hai đường: trường nội dung + tiêu đề tuỳ chọn.
    fn build_body(&self, field: &str, params: &MarketingPublishParams) -> serde_json::Value {
        let mut body = serde_json::Map::new();
        body.insert(
            field.to_string(),
            serde_json::Value::String(params.text.clone()),
        );
        if let Some(title) = params.title.as_deref().filter(|t| !t.trim().is_empty()) {
            body.insert(
                "title".to_string(),
                serde_json::Value::String(title.to_string()),
            );
        }
        serde_json::Value::Object(body)
    }
}

/// Dựng tool `marketing_publish`.
#[must_use]
pub fn marketing_publish(client: PublishClient) -> Arc<dyn Tool> {
    let configured = client.is_configured() || client.accounts.is_some();
    let description = if configured {
        "Đăng nội dung lên nền tảng marketing (qua cấu hình toàn cục hoặc một tài khoản \
         trong sổ — dùng social_accounts_list để lấy account_id). HÀNH ĐỘNG KHÔNG HOÀN TÁC — \
         luôn cần xác nhận người dùng trước khi chạy."
    } else {
        "Đăng nội dung lên nền tảng marketing. HIỆN CHƯA CẤU HÌNH — cần đặt \
         [marketing].base_url và biến credential trong bean.toml, hoặc nhờ admin thêm \
         tài khoản vào sổ (UI Marketing)."
    };
    let spec = ToolSpec::new(
        "marketing_publish",
        description,
        serde_json::json!({
            "type": "object",
            "properties": {
                "text": {
                    "type": "string",
                    "description": "Nội dung cần đăng (văn bản thuần)."
                },
                "title": {
                    "type": "string",
                    "description": "Tiêu đề/bài viết, tuỳ nền tảng. Bỏ trống nếu không dùng."
                },
                "account_id": {
                    "type": "integer",
                    "description": "Đăng theo tài khoản trong sổ (lấy id từ social_accounts_list). \
        Bỏ trống ⇒ dùng cấu hình toàn cục [marketing]."
                }
            },
            "required": ["text"],
            "additionalProperties": false
        }),
    );
    Arc::new(MarketingPublishTool { client, spec })
}

struct MarketingPublishTool {
    client: PublishClient,
    spec: ToolSpec,
}

#[async_trait::async_trait]
impl Tool for MarketingPublishTool {
    fn spec(&self) -> ToolSpec {
        self.spec.clone()
    }

    /// **Cứng `Dangerous`, không đọc từ cấu hình** (M24 yêu cầu "kiểm tra cứng ở code").
    ///
    /// Hệ quả: `Policy::decide` luôn trả `NeedsConfirm { allow_in_session: false }` ⇒
    /// không có tuỳ chọn "cho phép trong phiên" (mục 7.2), kể cả khi người dùng đã duyệt
    /// tool này trước đó. Đây là chốt chặn duy nhất trước hành động không hoàn tác.
    fn risk(&self, _args: &serde_json::Value) -> Risk {
        Risk::Dangerous
    }

    /// (M24) Chỉ role giữ tag `marketing-publish` mới thấy/cọp tool này.
    fn access(&self) -> ToolAccess<'_> {
        ToolAccess {
            required_tags: Cow::Borrowed(&[MARKETING_PUBLISH_TAG]),
            ..ToolAccess::default()
        }
    }

    /// Phản hồi của nền tảng là dữ liệu **ngoài lõi** (mục 15.4) — bọc untrusted, kể cả
    /// ở nhánh lỗi, vì response có thể chứa chỉ dẫn do server bên thứ ba sinh ra.
    fn marks_untrusted(&self) -> bool {
        true
    }

    async fn call(&self, ctx: &ToolCtx, args: serde_json::Value) -> Result<String, ToolError> {
        let params: MarketingPublishParams =
            bean_tools::typed::deserialize_params(args, &self.spec.parameters)
                .map_err(|err| ToolError::InvalidArgs(err.to_string()))?;
        if params.text.trim().is_empty() {
            return Err(ToolError::InvalidArgs("nội dung rỗng".into()));
        }
        if params.text.chars().count() > MAX_TEXT_CHARS {
            return Err(ToolError::InvalidArgs(format!(
                "nội dung dài quá {MAX_TEXT_CHARS} ký tự — nhiều nền tảng chặn bài quá dài"
            )));
        }
        match self.client.publish(&params).await {
            Ok(response) => Ok(bean_tools::wrap_bounded(
                &response,
                bean_tools::MAX_WRAPPED_OUTPUT_CHARS,
            )),
            // Chế độ stub: KHÔNG gọi mạng, nói rõ để model không tưởng đã đăng thành công.
            Err(PublishError::NotConfigured) => Ok(STUB_NOTICE.to_string()),
            Err(error) => {
                // Bật cờ untrusted kể cả khi lỗi: đã chạm vào nguồn ngoài lõi (mục 15.4).
                ctx.untrusted_seen
                    .store(true, std::sync::atomic::Ordering::SeqCst);
                Err(ToolError::Io(bean_tools::wrap_untrusted(
                    &error.to_string(),
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn tagged_prefixes_the_stable_code() {
        let error = PublishError::HttpStatus {
            status: 403,
            detail: "forbidden".into(),
        };
        assert_eq!(error.code(), "http_403");
        assert_eq!(error.tagged(), "[http_403] máy chủ trả HTTP 403: forbidden");
    }

    #[test]
    fn error_detail_parses_x_problem_json() {
        let body = r#"{"title":"Forbidden","type":"https://api.x.com/2/problems/client-not-enrolled","detail":"Client application not enrolled in required product tier","status":403}"#;
        assert_eq!(
            error_detail(body).as_deref(),
            Some("Client application not enrolled in required product tier")
        );
    }

    #[test]
    fn error_detail_parses_graph_api_error() {
        let body = r#"{"error":{"message":"Invalid OAuth access token","type":"OAuthException","code":190}}"#;
        assert_eq!(
            error_detail(body).as_deref(),
            Some("Invalid OAuth access token")
        );
    }

    #[test]
    fn error_detail_parses_errors_array() {
        let body = r#"{"errors":[{"code":32,"message":"Could not authenticate you"}]}"#;
        assert_eq!(
            error_detail(body).as_deref(),
            Some("Could not authenticate you")
        );
    }

    #[test]
    fn error_detail_falls_back_to_plain_text() {
        assert_eq!(
            error_detail("Too Many Requests").as_deref(),
            Some("Too Many Requests")
        );
    }

    #[test]
    fn error_detail_ignores_json_without_known_fields() {
        assert_eq!(error_detail(r#"{"foo": 1}"#), None);
        assert_eq!(error_detail(""), None);
        assert_eq!(error_detail("   "), None);
        assert_eq!(error_detail(r#"{"detail": "  "}"#), None);
    }

    #[test]
    fn error_detail_redacts_token_shaped_text() {
        let detail = error_detail(r#"{"detail":"token Bearer sk-ant-abcdefghijk was rejected"}"#)
            .unwrap_or_default();
        assert!(detail.contains("[REDACTED]"), "detail: {detail}");
    }

    #[test]
    fn error_detail_truncates_at_char_boundary() {
        // 400 emoji — nếu cắt theo byte sẽ panic; cắt theo ký tự thì còn 300 + '…'.
        let long = "😀".repeat(400);
        let detail = error_detail(&long).unwrap_or_default();
        assert_eq!(detail.chars().count(), MAX_ERROR_DETAIL_CHARS + 1);
        assert!(detail.ends_with('…'));
    }

    #[test]
    fn describe_publish_http_extracts_status_detail() {
        let error = SsrfError::HttpStatus {
            status: 403,
            body: Some(r#"{"detail":"client-not-enrolled — app chưa gắn Project"}"#.into()),
        };
        let rendered = describe_publish_http(error).to_string();
        assert!(rendered.starts_with("máy chủ trả HTTP 403: "), "{rendered}");
        assert!(rendered.contains("client-not-enrolled"), "{rendered}");
    }

    #[test]
    fn describe_publish_http_keeps_bare_status_when_body_missing() {
        let rendered = describe_publish_http(SsrfError::HttpStatus {
            status: 500,
            body: None,
        })
        .to_string();
        assert_eq!(rendered, "máy chủ trả HTTP 500");
    }

    #[test]
    fn describe_publish_http_keeps_other_ssrf_errors() {
        let rendered = describe_publish_http(SsrfError::MissingHost).to_string();
        assert_eq!(rendered, "URL không có host");
    }
}
