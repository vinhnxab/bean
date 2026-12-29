//! HTTP an toàn chống SSRF (agents.md mục 15.5).
//!
//! `SafeHttpClient` chỉ nhận URL `http(s)`. Địa chỉ IP viết trực tiếp bị kiểm tra trước
//! request; tên miền đi qua resolver tuỳ biển [`reqwest::dns::Resolve`], resolver này gọi
//! DNS ngay trước khi connector mở socket và **chỉ trả về IP toàn cục**. Vì reqwest dùng
//! đúng các `SocketAddr` trả về (không phân giải lần hai), kẻ tấn công không thể đổi DNS
//! giữa bước kiểm tra và bước kết nối.
//!
//! Redirect dùng policy tuỳ biển để xác thực lại scheme/host/IP ở *mọi* bước. System proxy
//! bị tắt để không né resolver, và toàn request có timeout. Body được giới hạn cả khi
//! khai báo `Content-Length` lẫn trong lúc streaming chunk.

use std::error::Error;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use secrecy::{ExposeSecret, SecretString};
use serde_json::Value;
use thiserror::Error;
use url::{Host, Url};

/// Số redirect tối đa của một lần fetch.
pub const MAX_REDIRECTS: usize = 5;
/// Deadline cho toàn request, gồm cả đọc body.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// Timeout riêng cho bước mở kết nối.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// Trần mặc định của body tải về, trước khi chuyển HTML sang text.
pub const DEFAULT_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// URL quá dài thường là dữ liệu lạ và có thể làm audit log phình to.
pub const MAX_URL_CHARS: usize = 4_096;
/// Deadline cho request upload (resumable upload video đẩy cả file lớn —
/// cần lâu hơn [`REQUEST_TIMEOUT`] rất nhiều).
pub const UPLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Lỗi có kiểm soát của HTTP client an toàn.
#[derive(Debug, Error)]
pub enum SsrfError {
    /// URL không parse được hoặc vượt giới hạn.
    #[error("URL không hợp lệ: {0}")]
    InvalidUrl(String),
    /// Chỉ `http` và `https` được phép.
    #[error("scheme `{0}` không được phép; chỉ chấp nhận http hoặc https")]
    UnsupportedScheme(String),
    /// URL phải có host.
    #[error("URL không có host")]
    MissingHost,
    /// Không gửi credential nhúng trong URL tới origin bên thứ ba.
    #[error("URL không được chứa username hoặc password")]
    EmbeddedCredentials,
    /// Host/IP bị chính sách SSRF chặn.
    #[error("mục tiêu bị chặn: {reason}")]
    BlockedTarget {
        /// Mô tả không chứa secret.
        reason: String,
    },
    /// DNS không còn địa chỉ public nào sau khi lọc.
    #[error("DNS `{host}` không trả về địa chỉ public an toàn")]
    NoPublicAddress {
        /// Host không tin cậy, chỉ dùng để báo lỗi.
        host: String,
    },
    /// DNS thất bại.
    #[error("không phân giải được DNS `{host}`: {message}")]
    DnsLookup {
        /// Host không tin cậy.
        host: String,
        /// Thông báo từ resolver hệ điều hành.
        message: String,
    },
    /// Chuỗi redirect vượt giới hạn.
    #[error("quá nhiều redirect (tối đa {max})")]
    TooManyRedirects {
        /// Giới hạn đã cấu hình.
        max: usize,
    },
    /// Server trả HTTP không thành công.
    #[error("máy chủ trả HTTP {status}")]
    HttpStatus {
        /// HTTP status; không echo URL/query vì có thể chứa token.
        status: u16,
        /// Body của response lỗi, giới hạn chặt (thường là problem+json của
        /// nền tảng API giải thích vì sao request bị từ chối). `None` khi body
        /// không đọc được (vượt trần, không UTF-8, rỗng) hoặc đường gọi không
        /// cần đọc (`fetch`/`fetch_bearer` giữ hành vi cũ, không đọc body lỗi).
        /// Không echo URL/query vì có thể chứa token.
        body: Option<String>,
    },
    /// Body vượt giới hạn, kể cả khi server không gửi `Content-Length`.
    #[error("body vượt giới hạn {limit} byte")]
    BodyTooLarge {
        /// Giới hạn thực tế của client.
        limit: usize,
    },
    /// Lỗi request/transport hoặc redirect policy.
    #[error("lỗi HTTP an toàn: {0}")]
    Request(#[source] reqwest::Error),
    /// Không dựng được HTTP client.
    #[error("không dựng được HTTP client an toàn: {0}")]
    Build(#[source] reqwest::Error),
    /// Server không trả header `Location` cho bước khởi tạo resumable upload
    /// (hoặc giá trị không parse được thành URL hợp lệ).
    #[error("máy chủ không trả header `Location` của phiên upload")]
    MissingLocation,
    /// Đường upload nhị phân không được seam HTTP này hỗ trợ — giá trị mặc định
    /// của các method upload trong trait `BearerPoster` (bản giả test cũ không
    /// cài upload sẽ trả lỗi này thay vì phải sửa).
    #[error("đường upload nhị phân không được seam HTTP này hỗ trợ")]
    UploadNotSupported,
    /// Đường sửa/xoá bài (`PUT`/`DELETE` Bearer) không được seam HTTP này hỗ
    /// trợ — giá trị mặc định của các method lifecycle trong trait `BearerPoster`
    /// (bản giả test cũ không cài sẽ trả lỗi này thay vì phải sửa).
    #[error("đường sửa/xoá bài (PUT/DELETE) không được seam HTTP này hỗ trợ")]
    MethodNotSupported,
}

/// Response đã đọc an toàn, dùng bởi `web_fetch`.
#[derive(Debug, Clone)]
pub struct FetchedPage {
    /// URL cuối cùng sau redirect.
    pub url: String,
    /// Content-Type gốc, nếu server gửi.
    pub content_type: Option<String>,
    /// Body đã giới hạn theo byte.
    pub body: Vec<u8>,
}

/// Client HTTP dùng cho mọi URL do model cung cấp.
#[derive(Clone)]
pub struct SafeHttpClient {
    client: Client,
    /// Client cùng chính sách SSRF nhưng timeout dài — riêng cho resumable
    /// upload (file video lớn cần nhiều hơn [`REQUEST_TIMEOUT`]).
    upload_client: Client,
    max_body_bytes: usize,
}

/// Dựng một client với đúng chính sách an toàn chung (resolver lọc IP, redirect
/// kiểm lại, không proxy) và timeout truyền vào.
fn safe_client(resolver: Arc<dyn Resolve>, timeout: Duration) -> Result<Client, SsrfError> {
    Client::builder()
        .dns_resolver(PublicDnsResolver { resolver })
        .redirect(redirect_policy(MAX_REDIRECTS))
        .referer(false)
        .no_proxy()
        .user_agent(concat!("bean/", env!("CARGO_PKG_VERSION")))
        .timeout(timeout)
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
        .map_err(SsrfError::Build)
}

impl std::fmt::Debug for SafeHttpClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SafeHttpClient")
            .field("max_body_bytes", &self.max_body_bytes)
            .finish_non_exhaustive()
    }
}

impl SafeHttpClient {
    /// Tạo client với resolver hệ điều hành, luôn lọc IP trước kết nối.
    ///
    /// # Errors
    /// Trả lỗi nếu thư viện HTTP không dựng được client.
    pub fn new() -> Result<Self, SsrfError> {
        Self::with_resolver(Arc::new(SystemDnsResolver), DEFAULT_MAX_BODY_BYTES)
    }

    fn with_resolver(resolver: Arc<dyn Resolve>, max_body_bytes: usize) -> Result<Self, SsrfError> {
        Ok(Self {
            client: safe_client(resolver.clone(), REQUEST_TIMEOUT)?,
            upload_client: safe_client(resolver, UPLOAD_TIMEOUT)?,
            max_body_bytes,
        })
    }

    /// Tải một URL và đọc body trong giới hạn.
    ///
    /// # Errors
    /// Trả lỗi URL/SSRF, HTTP, timeout hoặc body vượt giới hạn.
    pub async fn fetch(&self, raw_url: &str) -> Result<FetchedPage, SsrfError> {
        let url = validate_url(raw_url)?;
        let mut response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(map_request_error)?;
        let final_url = response.url().clone();
        // Redirect policy đã kiểm tra từng URL; kiểm tra lần cuối cũng bảo đảm caller khác
        // không thể tự bỏ qua policy bằng cách sửa đối tượng response.
        validate_url(final_url.as_str())?;
        let status = response.status();
        if !status.is_success() {
            return Err(SsrfError::HttpStatus {
                status: status.as_u16(),
                body: None,
            });
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = read_body_limited(&mut response, self.max_body_bytes).await?;
        Ok(FetchedPage {
            url: final_url.to_string(),
            content_type,
            body,
        })
    }

    /// Client chỉ dùng trong unit test của crate, ép một host giả về server local.
    #[cfg(test)]
    pub(crate) fn for_test(
        server_addr: std::net::SocketAddr,
        timeout: Duration,
        max_body_bytes: usize,
    ) -> Result<Self, SsrfError> {
        let build = |timeout: Duration| {
            Client::builder()
                .resolve_to_addrs("public.test", &[server_addr])
                .redirect(redirect_policy(MAX_REDIRECTS))
                .referer(false)
                .no_proxy()
                .timeout(timeout)
                .build()
                .map_err(SsrfError::Build)
        };
        Ok(Self {
            client: build(timeout)?,
            upload_client: build(timeout)?,
            max_body_bytes,
        })
    }

    /// Tải một URL kèm header `Authorization: Bearer <token>` (M22a — billing read-only).
    ///
    /// Dùng cho endpoint billing vì **mọi** cloud provider đều xác thực kiểu bearer, và
    /// endpoint lấy từ **cấu hình** chứ không phải do model sinh ra.
    ///
    /// Bất biến an toàn:
    /// * URL vẫn qua đúng [`validate_url`] và resolver chống SSRF như [`Self::fetch`] — không
    ///   có đường vòng nào bỏ qua được.
    /// * `token` là [`SecretString`]; **không bao giờ** đưa vào `Display`/`Debug`/log. Nó chỉ
    ///   sống trong header của request, và redirect cũng bị policy kiểm lại từng bước nên
    ///   header không bị đưa sang origin khác một cách âm thầm (xem [`redirect_policy`]).
    ///
    /// # Errors
    /// Như [`Self::fetch`].
    pub async fn fetch_bearer(
        &self,
        raw_url: &str,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        let url = validate_url(raw_url)?;
        let mut response = self
            .client
            .get(url)
            .bearer_auth(token.expose_secret())
            .send()
            .await
            .map_err(map_request_error)?;
        let final_url = response.url().clone();
        validate_url(final_url.as_str())?;
        let status = response.status();
        if !status.is_success() {
            // Đọc body lỗi (giới hạn chặt) để caller biết lý do — API nền tảng
            // (YouTube Data API) trả JSON giải thích vì sao request bị từ chối.
            let error_body = read_error_body(&mut response).await;
            return Err(SsrfError::HttpStatus {
                status: status.as_u16(),
                body: error_body,
            });
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = read_body_limited(&mut response, self.max_body_bytes).await?;
        Ok(FetchedPage {
            url: final_url.to_string(),
            content_type,
            body,
        })
    }

    /// `POST` form-urlencoded **không kèm credential** (OAuth token endpoint).
    /// URL luôn là hằng số trong code của caller — không nhận URL do model sinh
    /// ra; mọi bảo đảm SSRF của [`Self::fetch`] giữ nguyên (validate URL,
    /// resolver lọc IP, redirect kiểm lại từng bước, body giới hạn).
    ///
    /// # Errors
    /// Như [`Self::fetch`]; kèm body lỗi để caller đọc `error`/`error_description`
    /// của Google (ví dụ `invalid_grant` khi refresh token bị thu hồi).
    pub async fn post_form(
        &self,
        raw_url: &str,
        form: &[(&str, &str)],
    ) -> Result<FetchedPage, SsrfError> {
        let url = validate_url(raw_url)?;
        let mut response = self
            .client
            .post(url)
            .form(form)
            .send()
            .await
            .map_err(map_request_error)?;
        let final_url = response.url().clone();
        validate_url(final_url.as_str())?;
        let status = response.status();
        if !status.is_success() {
            let error_body = read_error_body(&mut response).await;
            return Err(SsrfError::HttpStatus {
                status: status.as_u16(),
                body: error_body,
            });
        }
        let body = read_body_limited(&mut response, self.max_body_bytes).await?;
        Ok(FetchedPage {
            url: final_url.to_string(),
            content_type: None,
            body,
        })
    }

    /// `POST` JSON kèm `Authorization: Bearer` (M24 — `marketing_publish`).
    ///
    /// Dùng cho endpoint lấy từ **cấu hình** (không phải do model sinh ra) với credential
    /// quyền tối thiểu "chỉ post". Mọi bảo đảm của [`Self::fetch_bearer`] giữ nguyên:
    /// URL qua [`validate_url`], resolver chống SSRF, redirect kiểm lại từ bước, body giới
    /// hạn, và `token` là [`SecretString`] không bao giờ vào log.
    ///
    /// # Errors
    /// Như [`Self::fetch`].
    pub async fn post_bearer(
        &self,
        raw_url: &str,
        payload: &Value,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        let url = validate_url(raw_url)?;
        let mut response = self
            .client
            .post(url)
            .bearer_auth(token.expose_secret())
            .json(payload)
            .send()
            .await
            .map_err(map_request_error)?;
        let final_url = response.url().clone();
        validate_url(final_url.as_str())?;
        let status = response.status();
        if !status.is_success() {
            // Đọc body lỗi (giới hạn chặt) để caller biết lý do — nền tảng API
            // (X, Facebook) trả problem+json giải thích vì sao request bị từ chối.
            let error_body = read_error_body(&mut response).await;
            return Err(SsrfError::HttpStatus {
                status: status.as_u16(),
                body: error_body,
            });
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = read_body_limited(&mut response, self.max_body_bytes).await?;
        Ok(FetchedPage {
            url: final_url.to_string(),
            content_type,
            body,
        })
    }

    /// Bước 1 của resumable upload (YouTube Data API v3 — `marketing_publish` với
    /// file video): `POST` JSON metadata kèm `Authorization: Bearer`, trả về URL
    /// phiên upload lấy từ header `Location`.
    ///
    /// Mọi bảo đảm của [`Self::post_bearer`] giữ nguyên (URL qua [`validate_url`],
    /// resolver lọc IP, redirect kiểm lại từng bước), cộng thêm:
    /// * dùng client timeout dài [`UPLOAD_TIMEOUT`] — bước tiếp theo là đẩy cả
    ///   file video, không thể nằm trong [`REQUEST_TIMEOUT`];
    /// * URL trả về được [`validate_url`] kiểm tra trước khi caller dùng —
    ///   không bao giờ trả về URL private/loopback kể cả khi nền tảng trả URL lạ.
    ///
    /// # Errors
    /// Như [`Self::fetch`]; thêm [`SsrfError::MissingLocation`] khi server không
    /// trả header `Location` hợp lệ.
    pub async fn post_bearer_resumable(
        &self,
        raw_url: &str,
        payload: &Value,
        token: &SecretString,
    ) -> Result<String, SsrfError> {
        let url = validate_url(raw_url)?;
        let mut response = self
            .upload_client
            .post(url)
            .bearer_auth(token.expose_secret())
            .json(payload)
            .send()
            .await
            .map_err(map_request_error)?;
        let status = response.status();
        if !status.is_success() {
            let error_body = read_error_body(&mut response).await;
            return Err(SsrfError::HttpStatus {
                status: status.as_u16(),
                body: error_body,
            });
        }
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .ok_or(SsrfError::MissingLocation)?
            .to_str()
            .map_err(|_| SsrfError::MissingLocation)?;
        // Location có thể là URL tương đối (RFC 7231) — ghép với URL cuối của
        // response rồi validate như mọi URL khác.
        let upload_url = response
            .url()
            .join(location.trim())
            .map_err(|_| SsrfError::MissingLocation)?;
        validate_url(upload_url.as_str())?;
        Ok(upload_url.to_string())
    }

    /// Bước 2 của resumable upload: `PUT` body nhị phân kèm `Authorization:
    /// Bearer` và `Content-Type` truyền vào, đọc response trong giới hạn.
    ///
    /// Dùng cho URL phiên upload trả về từ [`Self::post_bearer_resumable`] —
    /// nhưng URL vẫn qua đúng [`validate_url`] (phòng thủ song lập: caller khác
    /// cũng không thể đưa URL private vào đây).
    ///
    /// # Errors
    /// Như [`Self::fetch`].
    pub async fn put_bearer_binary(
        &self,
        raw_url: &str,
        body: Vec<u8>,
        content_type: &str,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        let url = validate_url(raw_url)?;
        let mut response = self
            .upload_client
            .put(url)
            .bearer_auth(token.expose_secret())
            .header(reqwest::header::CONTENT_TYPE, content_type)
            .body(body)
            .send()
            .await
            .map_err(map_request_error)?;
        let final_url = response.url().clone();
        validate_url(final_url.as_str())?;
        let status = response.status();
        if !status.is_success() {
            let error_body = read_error_body(&mut response).await;
            return Err(SsrfError::HttpStatus {
                status: status.as_u16(),
                body: error_body,
            });
        }
        let response_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = read_body_limited(&mut response, self.max_body_bytes).await?;
        Ok(FetchedPage {
            url: final_url.to_string(),
            content_type: response_type,
            body,
        })
    }

    /// Như [`Self::put_bearer_binary`] nhưng tự thêm header `Content-Range:
    /// bytes 0-{len-1}/{len}` — yêu cầu bắt buộc của TikTok Content Posting API
    /// (FILE_UPLOAD một chunk): PUT thiếu `Content-Range` bị máy chủ từ chối.
    /// Body gửi đi là nguyên file (đủ cả file trong một request), nên range luôn
    /// bắt đầu từ 0 và kết thúc tại `len-1` với tổng `len`.
    ///
    /// # Errors
    /// Như [`Self::fetch`].
    pub async fn put_bearer_binary_with_range(
        &self,
        raw_url: &str,
        body: Vec<u8>,
        content_type: &str,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        let total = body.len();
        let range = format!("bytes 0-{}/{total}", total.saturating_sub(1));
        let url = validate_url(raw_url)?;
        let mut response = self
            .upload_client
            .put(url)
            .bearer_auth(token.expose_secret())
            .header(reqwest::header::CONTENT_TYPE, content_type)
            .header(reqwest::header::CONTENT_RANGE, &range)
            .body(body)
            .send()
            .await
            .map_err(map_request_error)?;
        let final_url = response.url().clone();
        validate_url(final_url.as_str())?;
        let status = response.status();
        if !status.is_success() {
            let error_body = read_error_body(&mut response).await;
            return Err(SsrfError::HttpStatus {
                status: status.as_u16(),
                body: error_body,
            });
        }
        let response_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let response_body = read_body_limited(&mut response, self.max_body_bytes).await?;
        Ok(FetchedPage {
            url: final_url.to_string(),
            content_type: response_type,
            body: response_body,
        })
    }

    /// `PUT` JSON kèm `Authorization: Bearer` (M37 — sửa bài đã đăng, ví dụ
    /// `PUT /youtube/v3/videos?part=snippet`). Mọi bảo đảm của [`Self::post_bearer`
    /// ] giữ nguyên: URL qua [`validate_url`], resolver chống SSRF, redirect kiểm
    /// lại từ bước, body giới hạn, token không bao giờ vào log.
    ///
    /// # Errors
    /// Như [`Self::fetch`].
    pub async fn put_bearer_json(
        &self,
        raw_url: &str,
        payload: &Value,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        let url = validate_url(raw_url)?;
        let mut response = self
            .client
            .put(url)
            .bearer_auth(token.expose_secret())
            .json(payload)
            .send()
            .await
            .map_err(map_request_error)?;
        let final_url = response.url().clone();
        validate_url(final_url.as_str())?;
        let status = response.status();
        if !status.is_success() {
            let error_body = read_error_body(&mut response).await;
            return Err(SsrfError::HttpStatus {
                status: status.as_u16(),
                body: error_body,
            });
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = read_body_limited(&mut response, self.max_body_bytes).await?;
        Ok(FetchedPage {
            url: final_url.to_string(),
            content_type,
            body,
        })
    }

    /// `DELETE` kèm `Authorization: Bearer` (M37 — xoá bài đã đăng, ví dụ
    /// `DELETE /{post-id}` của Graph API). Không có body request; nền tảng trả
    /// `204`/`200` với body tuỳ ý (đọc trong giới hạn như mọi path khác).
    ///
    /// # Errors
    /// Như [`Self::fetch`].
    pub async fn delete_bearer(
        &self,
        raw_url: &str,
        token: &SecretString,
    ) -> Result<FetchedPage, SsrfError> {
        let url = validate_url(raw_url)?;
        let mut response = self
            .client
            .delete(url)
            .bearer_auth(token.expose_secret())
            .send()
            .await
            .map_err(map_request_error)?;
        let final_url = response.url().clone();
        validate_url(final_url.as_str())?;
        let status = response.status();
        if !status.is_success() {
            let error_body = read_error_body(&mut response).await;
            return Err(SsrfError::HttpStatus {
                status: status.as_u16(),
                body: error_body,
            });
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = read_body_limited(&mut response, self.max_body_bytes).await?;
        Ok(FetchedPage {
            url: final_url.to_string(),
            content_type,
            body,
        })
    }
}

/// Trần byte khi đọc body của response lỗi — đủ cho problem+json, không đủ để
/// một trang lỗi lớn làm phình lỗi/audit.
const MAX_ERROR_BODY_BYTES: usize = 16 * 1024;

/// Đọc body của response lỗi thành chuỗi UTF-8, trả `None` khi đọc thất bại
/// (body quá trần, lỗi transport) hoặc không phải UTF-8 — body lỗi chỉ là
/// thông tin phụ, không được phép che mất mã trạng thái.
async fn read_error_body(response: &mut reqwest::Response) -> Option<String> {
    let bytes = read_body_limited(response, MAX_ERROR_BODY_BYTES)
        .await
        .ok()?;
    String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.trim().is_empty())
}

/// Parse và kiểm tra URL trước khi gửi request.
///
/// # Errors
/// Trả lỗi nếu URL sai, không phải HTTP(S), chứa credential, thiếu host, hoặc host/IP
/// vi phạm chính sách mạng.
pub fn validate_url(raw_url: &str) -> Result<Url, SsrfError> {
    if raw_url.chars().count() > MAX_URL_CHARS {
        return Err(SsrfError::InvalidUrl(format!(
            "URL dài hơn {MAX_URL_CHARS} ký tự"
        )));
    }
    let url = Url::parse(raw_url).map_err(|err| SsrfError::InvalidUrl(err.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(SsrfError::UnsupportedScheme(url.scheme().to_owned()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(SsrfError::EmbeddedCredentials);
    }
    let host = url.host().ok_or(SsrfError::MissingHost)?.to_owned();
    match host {
        Host::Ipv4(ip) => ensure_public_ip(IpAddr::V4(ip))?,
        Host::Ipv6(ip) => ensure_public_ip(IpAddr::V6(ip))?,
        Host::Domain(domain) => {
            let normalized = domain.trim_end_matches('.').to_ascii_lowercase();
            if normalized == "localhost" || normalized.ends_with(".localhost") {
                return Err(SsrfError::BlockedTarget {
                    reason: format!("host local `{normalized}` bị chặn"),
                });
            }
        }
    }
    Ok(url)
}

/// Chặn mọi địa chỉ không phải global unicast.
///
/// IPv4 dùng danh sách CIDR đặc biệt cụ thể; IPv6 chỉ cho phép `2000::/3`, sau đó loại
/// các dải đặc biệt phổ biến (Teredo, 6to4, benchmark, documentation, ORCHID).
fn ensure_public_ip(ip: IpAddr) -> Result<(), SsrfError> {
    let allowed = match ip {
        IpAddr::V4(ip) => is_public_ipv4(ip),
        IpAddr::V6(ip) => is_public_ipv6(ip),
    };
    if allowed {
        Ok(())
    } else {
        Err(SsrfError::BlockedTarget {
            reason: format!("địa chỉ `{ip}` không thuộc mạng public"),
        })
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    // 0/8, 10/8, 100.64/10, 127/8, 169.254/16, 172.16/12, các dải đặc biệt,
    // multicast và reserved đều không phải public unicast.
    !(a == 0
        || a == 10
        || a == 127
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 0 && c == 2)
        || (a == 192 && b == 88 && c == 99)
        || (a == 192 && b == 168)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || a >= 224)
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_public_ipv4(mapped);
    }
    // IPv4-compatible ::a.b.c.d đã deprecated; không cho phép để tránh cách biểu diễn khác.
    if ip.to_ipv4().is_some() {
        return false;
    }
    let segment = ip.segments();
    // Global unicast hiện nằm trong 2000::/3. Ngoài ra loại các dải đặc biệt có thể che
    // địa chỉ IPv4 hoặc không định tuyến trực tiếp.
    (segment[0] & 0xe000) == 0x2000
        && !(segment[0] == 0x2001 && segment[1] == 0x0000) // Teredo 2001::/32
        && !(segment[0] == 0x2001 && segment[1] == 0x0002) // benchmarking 2001:2::/48
        && !(segment[0] == 0x2001 && (segment[1] & 0xfff0) == 0x0010) // ORCHID 2001:10::/28
        && !(segment[0] == 0x2001 && (segment[1] & 0xfff0) == 0x0020) // ORCHIDv2 2001:20::/28
        && !(segment[0] == 0x2001 && segment[1] == 0x0db8) // documentation
        && !(segment[0] == 0x2002) // 6to4 2002::/16
        && !(segment[0] == 0x3ffe) // 6bone đã lỗi thời
        && !(segment[0] == 0x3fff && (segment[1] & 0xf000) == 0) // documentation 3fff::/20
}

/// Resolver mặc định, gọi resolver của hệ điều hành qua Tokio.
#[derive(Debug, Default)]
struct SystemDnsResolver;

impl Resolve for SystemDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addresses = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|err| {
                    Box::new(SsrfError::DnsLookup {
                        host: host.clone(),
                        message: err.to_string(),
                    }) as Box<dyn Error + Send + Sync>
                })?
                .collect::<Vec<_>>();
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

/// Resolver bắt buộc của reqwest: mọi IP trả về đều phải là public unicast.
struct PublicDnsResolver {
    resolver: Arc<dyn Resolve>,
}

impl std::fmt::Debug for PublicDnsResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PublicDnsResolver")
    }
}

impl Resolve for PublicDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        let resolver = Arc::clone(&self.resolver);
        Box::pin(async move {
            let resolved = resolver.resolve(name).await?;
            let mut public = Vec::new();
            for address in resolved {
                if let Err(err) = ensure_public_ip(address.ip()) {
                    return Err(Box::new(err) as Box<dyn Error + Send + Sync>);
                }
                public.push(address);
            }
            if public.is_empty() {
                return Err(Box::new(SsrfError::NoPublicAddress { host }) as _);
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

/// Chính sách redirect kiểm tra lại toàn bộ URL đích trước khi reqwest theo.
fn redirect_policy(max: usize) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() > max {
            return attempt.error(SsrfError::TooManyRedirects { max });
        }
        match validate_url(attempt.url().as_str()) {
            Ok(_) => attempt.follow(),
            Err(err) => attempt.error(err),
        }
    })
}

/// Đọc response theo chunk, dừng ngay khi vượt trần; không dùng `.bytes()` không giới hạn.
pub(crate) async fn read_body_limited(
    response: &mut reqwest::Response,
    max_body_bytes: usize,
) -> Result<Vec<u8>, SsrfError> {
    if let Some(length) = response.content_length()
        && length > u64::try_from(max_body_bytes).unwrap_or(u64::MAX)
    {
        return Err(SsrfError::BodyTooLarge {
            limit: max_body_bytes,
        });
    }
    let mut body = Vec::with_capacity(max_body_bytes.min(64 * 1024));
    while let Some(chunk) = response.chunk().await.map_err(map_request_error)? {
        let next_len = body
            .len()
            .checked_add(chunk.len())
            .ok_or(SsrfError::BodyTooLarge {
                limit: max_body_bytes,
            })?;
        if next_len > max_body_bytes {
            return Err(SsrfError::BodyTooLarge {
                limit: max_body_bytes,
            });
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Giữ lại thông báo cụ thể từ redirect/resolver nếu reqwest đã bọc trong `Error::source`.
fn map_request_error(error: reqwest::Error) -> SsrfError {
    let mut source: Option<&(dyn Error + 'static)> = Some(&error);
    while let Some(current) = source {
        if let Some(inner) = current.downcast_ref::<SsrfError>() {
            match inner {
                SsrfError::InvalidUrl(message) => {
                    return SsrfError::InvalidUrl(message.clone());
                }
                SsrfError::UnsupportedScheme(scheme) => {
                    return SsrfError::UnsupportedScheme(scheme.clone());
                }
                SsrfError::MissingHost => return SsrfError::MissingHost,
                SsrfError::EmbeddedCredentials => return SsrfError::EmbeddedCredentials,
                SsrfError::BlockedTarget { reason } => {
                    return SsrfError::BlockedTarget {
                        reason: reason.clone(),
                    };
                }
                SsrfError::NoPublicAddress { host } => {
                    return SsrfError::NoPublicAddress { host: host.clone() };
                }
                SsrfError::DnsLookup { host, message } => {
                    return SsrfError::DnsLookup {
                        host: host.clone(),
                        message: message.clone(),
                    };
                }
                SsrfError::TooManyRedirects { max } => {
                    return SsrfError::TooManyRedirects { max: *max };
                }
                _ => {}
            }
        }
        source = current.source();
    }
    // Bỏ phần URL cuối của reqwest khỏi thông báo để tránh vô tình đưa query token vào log.
    SsrfError::Request(error.without_url())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::net::SocketAddr;
    use std::time::{Duration, Instant};

    use reqwest::dns::{Addrs, Name, Resolve, Resolving};
    use wiremock::matchers::{body_bytes, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    #[derive(Debug)]
    struct StaticResolver(Vec<SocketAddr>);

    impl Resolve for StaticResolver {
        fn resolve(&self, _name: Name) -> Resolving {
            let addresses = self.0.clone();
            Box::pin(async move { Ok(Box::new(addresses.into_iter()) as Addrs) })
        }
    }

    #[test]
    fn blocks_non_http_and_private_literal_targets() {
        for url in [
            "file:///etc/passwd",
            "http://127.0.0.1/",
            "http://localhost/",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.1/",
            "http://192.168.1.1/",
            "http://[::1]/",
            "http://[fe80::1]/",
            "http://[fc00::1]/",
            "http://[::ffff:127.0.0.1]/",
        ] {
            let error = validate_url(url).unwrap_err();
            assert!(
                matches!(
                    error,
                    SsrfError::UnsupportedScheme(_) | SsrfError::BlockedTarget { .. }
                ),
                "{url} phải bị chặn, nhận {error:?}"
            );
        }
    }

    #[tokio::test]
    async fn resolver_blocks_domain_that_points_to_private_ip() {
        let private = SocketAddr::from(([10, 0, 0, 1], 80));
        let client = SafeHttpClient::with_resolver(
            Arc::new(StaticResolver(vec![private])),
            DEFAULT_MAX_BODY_BYTES,
        )
        .unwrap();
        let error = client.fetch("http://internal.test/").await.unwrap_err();
        assert!(
            matches!(error, SsrfError::BlockedTarget { .. }),
            "resolver phải chặn trước socket: {error:?}"
        );
    }

    #[tokio::test]
    async fn redirect_to_private_ip_is_rejected_before_second_request() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/start"))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("Location", "http://169.254.169.254/latest/meta-data/"),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/latest/meta-data/"))
            .respond_with(ResponseTemplate::new(200).set_body_string("secret"))
            .expect(0)
            .mount(&server)
            .await;

        let client =
            SafeHttpClient::for_test(*server.address(), Duration::from_secs(2), 1024).unwrap();
        let error = client.fetch("http://public.test/start").await.unwrap_err();
        assert!(error.to_string().contains("bị chặn"), "{error:?}");
    }

    #[tokio::test]
    async fn body_limit_and_timeout_are_enforced() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/large"))
            .respond_with(ResponseTemplate::new(200).set_body_string("x".repeat(100)))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/slow"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string("late")
                    .set_delay(Duration::from_millis(200)),
            )
            .mount(&server)
            .await;
        let client =
            SafeHttpClient::for_test(*server.address(), Duration::from_millis(40), 32).unwrap();

        let error = client.fetch("http://public.test/large").await.unwrap_err();
        assert!(matches!(error, SsrfError::BodyTooLarge { limit: 32 }));

        let started = Instant::now();
        let error = client.fetch("http://public.test/slow").await.unwrap_err();
        assert!(matches!(error, SsrfError::Request(_)), "{error:?}");
        assert!(started.elapsed() < Duration::from_millis(150));
    }

    /// M37: `post_bearer` phải đọc kèm body của response lỗi (giới hạn chặt) —
    /// nền tảng API (X, Facebook) trả problem+json giải thích vì sao request bị từ chối.
    #[tokio::test]
    async fn post_bearer_captures_error_body_on_http_failure() {
        let server = MockServer::start().await;
        let problem =
            r#"{"title":"Forbidden","detail":"Client application not enrolled","status":403}"#;
        Mock::given(method("POST"))
            .and(path("/2/tweets"))
            .respond_with(ResponseTemplate::new(403).set_body_string(problem))
            .mount(&server)
            .await;
        let client =
            SafeHttpClient::for_test(*server.address(), Duration::from_secs(2), 1024).unwrap();
        let token = SecretString::from("tok-en-test");

        let error = client
            .post_bearer(
                "http://public.test/2/tweets",
                &serde_json::json!({"text": "xin chào"}),
                &token,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                error,
                SsrfError::HttpStatus {
                    status: 403,
                    body: Some(ref body)
                } if body.contains("Client application not enrolled")
            ),
            "phải giữ body lỗi, nhận: {error:?}"
        );
    }

    /// `fetch` giữ hành vi cũ: không đọc body lỗi (tránh đổi hành vi web_fetch).
    #[tokio::test]
    async fn fetch_does_not_capture_error_body() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/missing"))
            .respond_with(ResponseTemplate::new(404).set_body_string("không thấy"))
            .mount(&server)
            .await;
        let client =
            SafeHttpClient::for_test(*server.address(), Duration::from_secs(2), 1024).unwrap();

        let error = client
            .fetch("http://public.test/missing")
            .await
            .unwrap_err();
        assert!(
            matches!(
                error,
                SsrfError::HttpStatus {
                    status: 404,
                    body: None
                }
            ),
            "{error:?}"
        );
    }

    /// Bước 1 resumable: trả URL `Location` tuyệt đối; URL private phải bị chặn.
    #[tokio::test]
    async fn resumable_init_returns_validated_location_url() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/upload/init"))
            .and(header("authorization", "Bearer tok-en-test"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Location", "http://public.test/upload/session-1"),
            )
            .mount(&server)
            .await;
        let client =
            SafeHttpClient::for_test(*server.address(), Duration::from_secs(2), 1024).unwrap();
        let token = SecretString::from("tok-en-test");

        let upload_url = client
            .post_bearer_resumable(
                "http://public.test/upload/init",
                &serde_json::json!({"snippet": {"title": "video"}}),
                &token,
            )
            .await
            .unwrap();
        assert_eq!(upload_url, "http://public.test/upload/session-1");
    }

    /// `Location` tương đối được ghép với URL response rồi mới validate.
    #[tokio::test]
    async fn resumable_init_joins_relative_location() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/upload/init"))
            .respond_with(ResponseTemplate::new(200).insert_header("Location", "/upload/session-2"))
            .mount(&server)
            .await;
        let client =
            SafeHttpClient::for_test(*server.address(), Duration::from_secs(2), 1024).unwrap();
        let token = SecretString::from("tok-en-test");

        let upload_url = client
            .post_bearer_resumable(
                "http://public.test/upload/init",
                &serde_json::json!({}),
                &token,
            )
            .await
            .unwrap();
        assert_eq!(upload_url, "http://public.test/upload/session-2");
    }

    /// Thiếu `Location` ⇒ `MissingLocation` — caller không đoán mò URL upload.
    #[tokio::test]
    async fn resumable_init_without_location_is_missing_location_error() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/upload/init"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        let client =
            SafeHttpClient::for_test(*server.address(), Duration::from_secs(2), 1024).unwrap();
        let token = SecretString::from("tok-en-test");

        let error = client
            .post_bearer_resumable(
                "http://public.test/upload/init",
                &serde_json::json!({}),
                &token,
            )
            .await
            .unwrap_err();
        assert!(matches!(error, SsrfError::MissingLocation), "{error:?}");
    }

    /// Bước 2 resumable: PUT gửi đúng body + content-type + bearer, đọc được response.
    #[tokio::test]
    async fn put_bearer_binary_sends_body_and_content_type() {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path("/upload/session-1"))
            .and(header("authorization", "Bearer tok-en-test"))
            .and(header("content-type", "video/mp4"))
            .and(body_bytes(vec![1, 2, 3, 4]))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"id": "vid-1"})),
            )
            .mount(&server)
            .await;
        let client =
            SafeHttpClient::for_test(*server.address(), Duration::from_secs(2), 1024).unwrap();
        let token = SecretString::from("tok-en-test");

        let page = client
            .put_bearer_binary(
                "http://public.test/upload/session-1",
                vec![1, 2, 3, 4],
                "video/mp4",
                &token,
            )
            .await
            .unwrap();
        assert_eq!(page.body, br#"{"id":"vid-1"}"#);
        assert_eq!(page.content_type.as_deref(), Some("application/json"));
    }

    /// PUT kèm Content-Range (TikTok FILE_UPLOAD) — header được gửi đúng tổng
    /// số byte của body, response đọc được.
    #[tokio::test]
    async fn put_bearer_binary_with_range_sends_content_range() {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path("/upload/session-2"))
            .and(header("authorization", "Bearer tok-en-test"))
            .and(header("content-type", "video/mp4"))
            .and(header("content-range", "bytes 0-3/4"))
            .and(body_bytes(vec![1, 2, 3, 4]))
            .respond_with(ResponseTemplate::new(201).set_body_string(""))
            .mount(&server)
            .await;
        let client =
            SafeHttpClient::for_test(*server.address(), Duration::from_secs(2), 1024).unwrap();
        let token = SecretString::from("tok-en-test");

        let page = client
            .put_bearer_binary_with_range(
                "http://public.test/upload/session-2",
                vec![1, 2, 3, 4],
                "video/mp4",
                &token,
            )
            .await
            .unwrap();
        assert!(page.body.is_empty(), "TikTok trả 201 body rỗng");
    }

    /// PUT kèm Content-Range tới URL private (caller bị lừa) vẫn bị chặn.
    #[tokio::test]
    async fn put_bearer_binary_with_range_rejects_private_target() {
        let client = SafeHttpClient::for_test(
            SocketAddr::from(([127, 0, 0, 1], 9)),
            Duration::from_secs(2),
            1024,
        )
        .unwrap();
        let token = SecretString::from("tok-en-test");

        let error = client
            .put_bearer_binary_with_range(
                "http://127.0.0.1:8080/upload",
                vec![],
                "video/mp4",
                &token,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                error,
                SsrfError::BlockedTarget { .. } | SsrfError::MissingHost
            ),
            "{error:?}"
        );
    }

    /// PUT tới URL private (caller bị lừa) vẫn bị chặn tại validate_url.
    #[tokio::test]
    async fn put_bearer_binary_rejects_private_target() {
        let client = SafeHttpClient::for_test(
            SocketAddr::from(([127, 0, 0, 1], 9)),
            Duration::from_secs(2),
            1024,
        )
        .unwrap();
        let token = SecretString::from("tok-en-test");

        let error = client
            .put_bearer_binary("http://127.0.0.1:8080/upload", vec![], "video/mp4", &token)
            .await
            .unwrap_err();
        assert!(
            matches!(
                error,
                SsrfError::BlockedTarget { .. } | SsrfError::MissingHost
            ),
            "{error:?}"
        );
    }
}
