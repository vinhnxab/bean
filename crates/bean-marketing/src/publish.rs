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
use bean_security::{FetchedPage, SafeHttpClient, SsrfError};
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
    /// Response không phải UTF-8.
    #[error("response publish không phải UTF-8")]
    NotUtf8,
    /// Lỗi đọc sổ tài khoản từ store.
    #[error("lỗi đọc sổ tài khoản: {0}")]
    Store(String),
}

/// Thông báo khi chưa cấu hình — nói rõ **chưa có gì được đăng**.
const STUB_NOTICE: &str = "\
CHƯA CẤU HÌNH: chưa có gì được đăng cả. Có hai cách: (1) đặt [marketing].base_url và \
biến môi trường [marketing].api_key_env trong bean.toml, hoặc (2) nhờ admin thêm tài \
khoạn vào sổ tài khoản mạng xã hội (UI Marketing) rồi dùng account_id.";

/// Preset đích đăng cho nền tảng có API thuần văn bản: `(URL, trường nội dung)`.
/// TikTok/YouTube không có preset — bắt buộc `account.endpoint` (proxy/Zapier).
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
        let page = http.post_bearer(url, &body, key).await?;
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
        let page = http.post_bearer(&url, &body, &token).await?;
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
