//! Client OAuth 2.0 của sổ tài khoản MXH (M37.5) — bảng profile per-platform
//! và vòng đổi `code` lấy token, tách khỏi handler để giữ ranh giới nghiệp vụ.
//!
//! # Ranh giới bảo mật
//!
//! * Điểm OAuth là **hằng số trong code** (bảng profile), không phải đầu vào
//!   người dùng — không cần rào SSRF của `SafeHttpClient`.
//! * URL ủy quyền chỉ chứa `client_id` (public); `client_secret` không bao giờ
//!   nằm trong URL, chỉ đi vào request đổi token ở đây.
//! * Giá trị token không bao giờ log; [`OauthError`] chỉ mang mã lỗi + mô tả
//!   chuẩn của nền tảng, không dội secret.

use base64::Engine as _;
use reqwest::Client;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Cách trình bày credential khi đổi code lấy token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientAuth {
    /// HTTP Basic `client_id:client_secret` (X, YouTube).
    Basic,
    /// Tham số form trên POST (TikTok dùng `client_key`).
    FormParams {
        /// Tên tham số id nền tảng mong đợi.
        id_param: &'static str,
    },
    /// Tham số query trên GET (Facebook — documented API).
    QueryParams {
        /// Tên tham số id nền tảng mong đợi.
        id_param: &'static str,
    },
}

/// Điểm OAuth của một nền tảng — toàn bộ là hằng số, không có đầu vào người dùng.
pub(super) struct OauthProfile {
    /// URL trang ủy quyền (trình duyệt mở).
    pub(super) authorize_url: &'static str,
    /// URL đổi code lấy token (server gọi).
    pub(super) token_url: &'static str,
    /// Scope theo đúng cú pháp phân tách của nền tảng.
    pub(super) scope: &'static str,
    client_auth: ClientAuth,
    /// Bật PKCE S256 (verifier giữ ở server, chỉ challenge đi qua browser).
    pub(super) pkce: bool,
    /// Tên tham số client id trên URL authorize — TikTok dùng `client_key`,
    /// các nền tảng khác dùng `client_id` (chuẩn OAuth 2.0).
    pub(super) authorize_id_param: &'static str,
    /// Tham số authorize bổ sung (YouTube cần `access_type=offline` để có refresh token).
    pub(super) extra_authorize: &'static [(&'static str, &'static str)],
}

/// Bảng profile — thêm nền tảng mới là thêm một nhánh, không sửa handler (OCP).
#[must_use]
pub(super) fn oauth_profile(platform: &str) -> Option<OauthProfile> {
    match platform {
        "x" => Some(OauthProfile {
            authorize_url: "https://x.com/i/oauth2/authorize",
            token_url: "https://api.x.com/2/oauth2/token",
            scope: "tweet.read tweet.write users.read offline.access",
            client_auth: ClientAuth::Basic,
            pkce: true,
            authorize_id_param: "client_id",
            extra_authorize: &[],
        }),
        "facebook" => Some(OauthProfile {
            authorize_url: "https://www.facebook.com/v21.0/dialog/oauth",
            token_url: "https://graph.facebook.com/v21.0/oauth/access_token",
            scope: "pages_manage_posts,pages_read_engagement,pages_show_list",
            client_auth: ClientAuth::QueryParams {
                id_param: "client_id",
            },
            pkce: false,
            authorize_id_param: "client_id",
            extra_authorize: &[],
        }),
        "tiktok" => Some(OauthProfile {
            authorize_url: "https://www.tiktok.com/v2/auth/authorize/",
            token_url: "https://open.tiktokapis.com/v2/oauth/token/",
            scope: "user.info.basic,video.publish,video.upload",
            client_auth: ClientAuth::FormParams {
                id_param: "client_key",
            },
            pkce: true,
            authorize_id_param: "client_key",
            extra_authorize: &[],
        }),
        "youtube" => Some(OauthProfile {
            authorize_url: "https://accounts.google.com/o/oauth2/v2/auth",
            token_url: "https://oauth2.googleapis.com/token",
            scope: "https://www.googleapis.com/auth/youtube.upload \
                    https://www.googleapis.com/auth/youtube.readonly \
                    https://www.googleapis.com/auth/youtube.force-ssl",
            client_auth: ClientAuth::Basic,
            pkce: true,
            authorize_id_param: "client_id",
            extra_authorize: &[("access_type", "offline"), ("prompt", "consent")],
        }),
        _ => None,
    }
}

/// Percent-encode một giá trị query theo RFC 3986 (kể cả khoảng trắng → `%20`,
/// không dùng `+` — X yêu cầu scope dạng `%20`).
#[must_use]
fn query_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Dựng URL ủy quyền — client_secret không bao giờ nằm trong URL.
#[must_use]
pub(super) fn build_authorize_url(
    profile: &OauthProfile,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    challenge: Option<&str>,
) -> String {
    let mut pairs: Vec<(&str, String)> = vec![
        ("response_type", "code".into()),
        (profile.authorize_id_param, client_id.to_string()),
        ("redirect_uri", redirect_uri.to_string()),
        ("scope", profile.scope.to_string()),
        ("state", state.to_string()),
    ];
    if let Some(challenge) = challenge {
        pairs.push(("code_challenge", challenge.to_string()));
        pairs.push(("code_challenge_method", "S256".into()));
    }
    for (key, value) in profile.extra_authorize {
        pairs.push((key, (*value).to_string()));
    }
    let separator = if profile.authorize_url.contains('?') {
        "&"
    } else {
        "?"
    };
    let query = pairs
        .iter()
        .map(|(key, value)| format!("{key}={}", query_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{}{separator}{query}", profile.authorize_url)
}

/// PKCE: verifier 64 ký tự base64url + challenge S256.
pub(super) fn pkce_pair() -> (String, String) {
    let verifier_bytes = random_bytes(48);
    let verifier = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(verifier_bytes);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

fn random_bytes(len: usize) -> Vec<u8> {
    let mut bytes = vec![0_u8; len];
    let _ = getrandom::fill(&mut bytes);
    bytes
}

/// `state` ủy quyền — 16 byte ngẫu nhiên dạng hex, xác minh khi callback quay về.
#[must_use]
pub(super) fn random_state() -> String {
    let bytes = random_bytes(16);
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Token trả về từ nền tảng — giá trị không bao giờ log.
pub(super) struct TokenPayload {
    pub(super) access_token: String,
    pub(super) refresh_token: Option<String>,
    pub(super) scope: String,
    pub(super) expires_in: u64,
}

/// Lỗi đổi token — message cho client, không bao giờ chứa giá trị token.
#[derive(Debug, thiserror::Error)]
pub(super) enum OauthError {
    #[error("nền tảng trả lỗi (HTTP {status}): {detail}")]
    Platform { status: u16, detail: String },
    #[error("phản hồi token không đúng dạng JSON mong đợi")]
    Malformed,
    #[error("lỗi mạng tới điểm token của nền tảng: {0}")]
    Network(String),
}

/// Đổi `code` lấy token. `verifier` chỉ có khi profile dùng PKCE.
pub(super) async fn exchange_code(
    http: &Client,
    profile: &OauthProfile,
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
    verifier: Option<&str>,
) -> Result<TokenPayload, OauthError> {
    let mut extra: Vec<(&'static str, &str)> = vec![("code", code), ("redirect_uri", redirect_uri)];
    if let Some(verifier) = verifier {
        extra.push(("code_verifier", verifier));
    }
    extra.push(("grant_type", "authorization_code"));
    send_token_request(http, profile, client_id, client_secret, extra).await
}

/// Làm mới access token từ refresh token (grant `refresh_token`) — cùng ba biến
/// thể `client_auth` như đổi code. Nền tảng có thể trả refresh token mới (X
/// luân phiên) hoặc không (Google tái dùng) — caller giữ slot cũ khi thiếu.
pub(super) async fn refresh_access_token(
    http: &Client,
    profile: &OauthProfile,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> Result<TokenPayload, OauthError> {
    let extra: Vec<(&'static str, &str)> = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
    ];
    send_token_request(http, profile, client_id, client_secret, extra).await
}

/// Gửi request đổi token với đúng biến thể `client_auth` của nền tảng và parse
/// response — dùng chung cho cả hai grant (`authorization_code`, `refresh_token`).
async fn send_token_request(
    http: &Client,
    profile: &OauthProfile,
    client_id: &str,
    client_secret: &str,
    extra: Vec<(&'static str, &str)>,
) -> Result<TokenPayload, OauthError> {
    let request = match profile.client_auth {
        ClientAuth::Basic => {
            let form: Vec<(&str, &str)> = extra.clone();
            http.post(profile.token_url)
                .basic_auth(client_id, Some(client_secret))
                .form(&form)
        }
        ClientAuth::FormParams { id_param } => {
            let mut form = extra.clone();
            form.push((id_param, client_id));
            form.push(("client_secret", client_secret));
            http.post(profile.token_url).form(&form)
        }
        ClientAuth::QueryParams { id_param } => {
            let mut form = extra.clone();
            form.push((id_param, client_id));
            form.push(("client_secret", client_secret));
            http.get(profile.token_url).query(&form)
        }
    };
    let response = request
        .send()
        .await
        .map_err(|error| OauthError::Network(error.to_string()))?;
    parse_token_response(response).await
}

/// Parse response token của nền tảng — giá trị token không bao giờ log.
async fn parse_token_response(response: reqwest::Response) -> Result<TokenPayload, OauthError> {
    let status = response.status().as_u16();
    let body: Value = response.json().await.map_err(|_| OauthError::Malformed)?;
    if !(200..300).contains(&status) {
        return Err(OauthError::Platform {
            status,
            detail: platform_error_detail(&body),
        });
    }
    let Some(access_token) = body
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return Err(OauthError::Malformed);
    };
    Ok(TokenPayload {
        access_token,
        refresh_token: body
            .get("refresh_token")
            .and_then(Value::as_str)
            .map(str::to_string),
        scope: body
            .get("scope")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        expires_in: body
            .get("expires_in")
            .and_then(Value::as_u64)
            .unwrap_or_default(),
    })
}

/// Trích trường lỗi chuẩn của nền tảng — không dùng các trường lạ (tránh dội
/// dữ liệu không kiểm soát vào UI).
#[must_use]
fn platform_error_detail(body: &Value) -> String {
    let pick = |key: &str| {
        body.get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    pick("error_description")
        .or_else(|| pick("error_message"))
        .or_else(|| pick("error"))
        .unwrap_or_else(|| "không có chi tiết".to_string())
}

#[cfg(test)]
mod tests {
    // Test module: unwrap/expect/panic được phép — cùng quy ước với tests/.
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    #[test]
    fn query_encode_escapes_space_and_reserved() {
        assert_eq!(
            query_encode("tweet.read tweet.write"),
            "tweet.read%20tweet.write"
        );
        assert_eq!(
            query_encode("https://example.com/cb?a=1"),
            "https%3A%2F%2Fexample.com%2Fcb%3Fa%3D1"
        );
        assert_eq!(query_encode("abc-._~123"), "abc-._~123");
    }

    #[test]
    fn authorize_url_contains_pkce_and_scope_but_not_secret() {
        let profile = oauth_profile("x").expect("x profile");
        let url = build_authorize_url(
            &profile,
            "client-id",
            "https://example.com/callback",
            "s1",
            Some("ch1"),
        );
        assert!(url.starts_with("https://x.com/i/oauth2/authorize?"));
        assert!(url.contains("client_id=client-id"));
        assert!(url.contains("state=s1"));
        assert!(url.contains("code_challenge=ch1"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("scope=tweet.read%20tweet.write"));
        assert!(!url.contains("secret"));
        // Nền tảng không PKCE không có challenge.
        let facebook = oauth_profile("facebook").expect("fb profile");
        let url = build_authorize_url(&facebook, "app-id", "https://example.com/cb", "s2", None);
        assert!(!url.contains("code_challenge"));
    }

    #[test]
    fn tiktok_authorize_uses_client_key_param() {
        let profile = oauth_profile("tiktok").expect("tiktok profile");
        let url = build_authorize_url(
            &profile,
            "sb-client-key",
            "https://example.com/callback",
            "s3",
            Some("ch3"),
        );
        assert!(url.starts_with("https://www.tiktok.com/v2/auth/authorize/?"));
        assert!(url.contains("client_key=sb-client-key"));
        assert!(!url.contains("client_id="));
        assert!(url.contains("code_challenge=ch3"));
        assert!(!url.contains("secret"));
    }

    #[test]
    fn profiles_cover_all_social_platforms() {
        for platform in bean_types::rbac::SOCIAL_PLATFORMS {
            assert!(
                oauth_profile(platform).is_some(),
                "thiếu profile {platform}"
            );
        }
        assert!(oauth_profile("mastodon").is_none());
    }

    #[test]
    fn pkce_challenge_matches_verifier() {
        let (verifier, challenge) = pkce_pair();
        assert_eq!(verifier.len(), 64);
        let digest = Sha256::digest(verifier.as_bytes());
        assert_eq!(
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest),
            challenge
        );
    }

    #[tokio::test]
    async fn exchange_code_sends_basic_auth_and_pkce() {
        let server = wiremock::MockServer::start().await;
        let basic = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("client-id:client-secret"),
        );
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::path("/token"))
            .and(wiremock::matchers::header("Authorization", basic.as_str()))
            .and(wiremock::matchers::header(
                "Authorization",
                "Basic Y2xpZW50LWlkOmNsaWVudC1zZWNyZXQ=",
            ))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "access_token": "at-1",
                    "refresh_token": "rt-1",
                    "scope": "tweet.read",
                    "expires_in": 7200
                })),
            )
            .mount(&server)
            .await;

        let profile = OauthProfile {
            authorize_url: "https://x.com/i/oauth2/authorize",
            token_url: Box::leak(format!("{}/token", server.uri()).into_boxed_str()),
            scope: "tweet.read",
            client_auth: ClientAuth::Basic,
            pkce: true,
            authorize_id_param: "client_id",
            extra_authorize: &[],
        };
        let payload = exchange_code(
            &Client::new(),
            &profile,
            "client-id",
            "client-secret",
            "the-code",
            "https://example.com/cb",
            Some("the-verifier"),
        )
        .await
        .expect("exchange");
        assert_eq!(payload.access_token, "at-1");
        assert_eq!(payload.refresh_token.as_deref(), Some("rt-1"));
        assert_eq!(payload.expires_in, 7200);

        let requests = server.received_requests().await.expect("requests");
        let body = String::from_utf8(requests[0].body.clone()).expect("utf8");
        assert!(body.contains("code=the-code"));
        assert!(body.contains("code_verifier=the-verifier"));
        assert!(body.contains("grant_type=authorization_code"));
    }

    #[tokio::test]
    async fn exchange_code_surfaces_platform_error() {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .respond_with(
                wiremock::ResponseTemplate::new(400).set_body_json(serde_json::json!({
                    "error": "invalid_grant",
                    "error_description": "mã đã được dùng"
                })),
            )
            .mount(&server)
            .await;
        let profile = OauthProfile {
            authorize_url: "https://x.com/i/oauth2/authorize",
            token_url: Box::leak(format!("{}/token", server.uri()).into_boxed_str()),
            scope: "s",
            client_auth: ClientAuth::Basic,
            pkce: false,
            authorize_id_param: "client_id",
            extra_authorize: &[],
        };
        let error = exchange_code(
            &Client::new(),
            &profile,
            "id",
            "secret",
            "code",
            "https://example.com/cb",
            None,
        )
        .await
        .err()
        .expect("must fail");
        let message = error.to_string();
        // `platform_error_detail` ưu tiên `error_description` — message surface
        // cho admin là description + mã HTTP, không phải mã lỗi thô.
        assert!(message.contains("HTTP 400"), "{message}");
        assert!(message.contains("mã đã được dùng"), "{message}");
        assert!(!message.contains("secret"), "không dội secret: {message}");
    }

    /// Refresh grant (Basic auth): gửi `grant_type=refresh_token` + refresh token,
    /// giữ cả `refresh_token` mới khi nền tảng luân phiên.
    #[tokio::test]
    async fn refresh_sends_refresh_grant_and_parses_payload() {
        let server = wiremock::MockServer::start().await;
        let basic = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("client-id:client-secret"),
        );
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .and(wiremock::matchers::header("Authorization", basic.as_str()))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "access_token": "at-new",
                    "refresh_token": "rt-new",
                    "scope": "tweet.read",
                    "expires_in": 7200
                })),
            )
            .mount(&server)
            .await;
        let profile = OauthProfile {
            authorize_url: "https://x.com/i/oauth2/authorize",
            token_url: Box::leak(format!("{}/token", server.uri()).into_boxed_str()),
            scope: "tweet.read",
            client_auth: ClientAuth::Basic,
            pkce: true,
            authorize_id_param: "client_id",
            extra_authorize: &[],
        };
        let payload = refresh_access_token(
            &Client::new(),
            &profile,
            "client-id",
            "client-secret",
            "rt-old",
        )
        .await
        .expect("refresh");
        assert_eq!(payload.access_token, "at-new");
        assert_eq!(payload.refresh_token.as_deref(), Some("rt-new"));

        let requests = server.received_requests().await.expect("requests");
        let body = String::from_utf8(requests[0].body.clone()).expect("utf8");
        assert!(body.contains("grant_type=refresh_token"), "{body}");
        assert!(body.contains("refresh_token=rt-old"), "{body}");
        assert!(
            !body.contains("client_secret="),
            "Basic auth không đặt secret vào form: {body}"
        );
    }

    /// Google không trả refresh token mới khi refresh — payload `refresh_token = None`
    /// là bình thường (caller giữ slot cũ).
    #[tokio::test]
    async fn refresh_without_new_refresh_token_still_succeeds() {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "access_token": "at-new",
                    "expires_in": 3600
                })),
            )
            .mount(&server)
            .await;
        let profile = OauthProfile {
            authorize_url: "https://accounts.google.com/o/oauth2/v2/auth",
            token_url: Box::leak(format!("{}/token", server.uri()).into_boxed_str()),
            scope: "yt",
            client_auth: ClientAuth::Basic,
            pkce: true,
            authorize_id_param: "client_id",
            extra_authorize: &[],
        };
        let payload = refresh_access_token(&Client::new(), &profile, "id", "secret", "rt-old")
            .await
            .expect("refresh không cần refresh_token mới");
        assert_eq!(payload.access_token, "at-new");
        assert_eq!(payload.refresh_token, None);
    }

    /// Refresh token hết hạn ⇒ lỗi platform surface cho admin, không dội token.
    #[tokio::test]
    async fn refresh_surfaces_platform_error() {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("POST"))
            .respond_with(
                wiremock::ResponseTemplate::new(400).set_body_json(serde_json::json!({
                    "error": "invalid_grant",
                    "error_description": "Token has been expired or revoked"
                })),
            )
            .mount(&server)
            .await;
        let profile = OauthProfile {
            authorize_url: "https://accounts.google.com/o/oauth2/v2/auth",
            token_url: Box::leak(format!("{}/token", server.uri()).into_boxed_str()),
            scope: "yt",
            client_auth: ClientAuth::Basic,
            pkce: true,
            authorize_id_param: "client_id",
            extra_authorize: &[],
        };
        let error = refresh_access_token(&Client::new(), &profile, "id", "secret", "rt-old")
            .await
            .err()
            .expect("phải lỗi");
        let message = error.to_string();
        assert!(message.contains("HTTP 400"), "{message}");
        assert!(message.contains("revoked"), "{message}");
        assert!(
            !message.contains("rt-old"),
            "không dội refresh token: {message}"
        );
    }
}
