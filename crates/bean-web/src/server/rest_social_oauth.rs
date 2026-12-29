//! Kết nối OAuth 2.0 cho sổ tài khoản MXH (M37.5) — chạy từ UI Cài đặt, thay
//! luồng terminal (`scripts/x_oauth2_token.py`). Bảng profile per-platform và
//! vòng đổi token nằm ở [`super::social_oauth_client`]; slot secret ở
//! [`super::social_slots`].
//!
//! # Luồng (paste-back callback)
//!
//! 1. `POST /api/social/oauth/start` — đọc Client ID/Secret từ `secrets.env`,
//!    sinh `state` + PKCE, trả URL ủy quyền. Chưa ghi gì, nên chỉ cần admin.
//! 2. Admin mở URL trong trình duyệt, ủy quyền trên nền tảng; nền tảng chuyển
//!    tới Callback URI đã đăng ký. Khi Callback URI trỏ về chính bean
//!    (`GET /callback` — ví dụ `https://ten-mien/callback`), trang [`
//!    `oauth_callback_page`] hiện URL cần dán kèm trạng thái phiên, thay vì
//!    400/SPA khiến admin tưởng luồng hỏng.
//! 3. `POST /api/social/oauth/complete` — admin dán lại nguyên văn URL callback
//!    (+ step-up mật khẩu vì bước này ghi secret). Server đổi code lấy token và
//!    ghi slot token + refresh vào `secrets.env` (tên slot cùng nhóm với
//!    `credential_env`).
//!
//! # Ranh giới bảo mật
//!
//! * Phiên chờ callback sống **trong bộ nhớ tiến trình**, TTL 10 phút, dùng
//!   đúng một lần (`take` xoá ngay); mất khi restart — bấm kết nối lại là xong.
//! * `state` xác minh theo giá trị đã sinh (chống CSRF); không khớp là từ chối.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use axum_extra::extract::cookie::CookieJar;
use reqwest::Client;
use secrecy::{ExposeSecret, SecretString};

use bean_settings::SecretSlotRegistry;

use super::rest_settings::{peer_ip, require_admin, required_audit, secret_store_of, step_up};
use super::rest_social::record_social_audit;
use super::social_oauth_client::{
    build_authorize_url, exchange_code, oauth_profile, pkce_pair, random_state,
    refresh_access_token,
};
use super::social_slots::{sibling_slot, write_token};
use super::{ApiFailure, ApiResult, WebState, require_user};

use crate::api_types::{
    SocialOauthCompleteRequest, SocialOauthCompleteResponse, SocialOauthRefreshRequest,
    SocialOauthRefreshResponse, SocialOauthStartRequest, SocialOauthStartResponse,
};

/// TTL phiên chờ callback — dán muộn hơn phải bắt đầu lại (bấm Kết nối).
const PENDING_TTL: Duration = Duration::from_secs(600);
/// Trần số phiên chờ đồng thời; dư dả cho mọi tình huống admin thật.
const PENDING_CAP: usize = 64;
/// Trần ký tự Callback URI — chặn rác, không phải giới hạn nghiệp vụ.
const REDIRECT_MAX: usize = 500;

/// Phiên OAuth đang chờ người dùng dán lại callback.
struct PendingOauth {
    account_id: i64,
    redirect_uri: String,
    /// PKCE verifier; rỗng khi nền tảng không dùng PKCE.
    verifier: String,
    expires_at: Instant,
}

/// Kho phiên chờ trong bộ nhớ — mỗi [`WebState`] một instance, mất khi restart
/// là hành vi chấp nhận được (admin bấm kết nối lại).
#[derive(Clone)]
pub(crate) struct OauthSessions {
    inner: Arc<tokio::sync::Mutex<HashMap<String, PendingOauth>>>,
    /// HTTP client dùng chung cho đổi token (timeout chặn treo request).
    http: Client,
}

impl OauthSessions {
    /// Dựng kho rỗng — gọi một lần trong `WebState::new`.
    #[must_use]
    pub(crate) fn new() -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_default();
        Self {
            inner: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            http,
        }
    }

    async fn insert(&self, state: String, pending: PendingOauth) -> Result<(), ApiFailure> {
        let mut guard = self.inner.lock().await;
        let now = Instant::now();
        guard.retain(|_, entry| entry.expires_at > now);
        if guard.len() >= PENDING_CAP {
            return Err(ApiFailure::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "oauth_busy",
                "quá nhiều phiên kết nối đang chờ — thử lại sau ít phút",
            ));
        }
        guard.insert(state, pending);
        Ok(())
    }

    /// Kiểm tra `state` có khớp một phiên đang chờ còn hạn — **không tiêu thụ**
    /// (khác [`Self::take`]): trang callback `/callback` chỉ hiển thị trạng thái
    /// để admin biết có thể dán; bước ghi secret vẫn phải qua `complete`/`take`
    /// (single-use, step-up mật khẩu — D19.5).
    async fn peek(&self, state: &str) -> bool {
        let guard = self.inner.lock().await;
        guard
            .get(state)
            .is_some_and(|pending| pending.expires_at > Instant::now())
    }

    /// Lấy và xoá phiên (dùng đúng một lần); trả `None` khi state lạ hoặc hết hạn.
    async fn take(&self, state: &str) -> Option<PendingOauth> {
        let mut guard = self.inner.lock().await;
        let pending = guard.remove(state)?;
        if pending.expires_at <= Instant::now() {
            return None;
        }
        Some(pending)
    }
}

/// `POST /api/social/oauth/start` — sinh URL ủy quyền (admin, không step-up).
pub(super) async fn social_oauth_start(
    State(state): State<WebState>,
    jar: CookieJar,
    Json(request): Json<SocialOauthStartRequest>,
) -> ApiResult<Json<SocialOauthStartResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;

    let accounts = state
        .store
        .list_social_accounts(false)
        .await
        .map_err(|_| ApiFailure::internal())?;
    let Some(account) = accounts
        .iter()
        .find(|account| account.id == request.account_id)
    else {
        return Err(ApiFailure::new(
            StatusCode::NOT_FOUND,
            "account_not_found",
            "không có tài khoản với id này",
        ));
    };
    let Some(profile) = oauth_profile(&account.platform) else {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "oauth_unsupported",
            format!(
                "nền tảng `{}` chưa hỗ trợ kết nối OAuth trong UI",
                account.platform
            ),
        ));
    };

    let redirect_uri = request.redirect_uri.trim().to_string();
    if redirect_uri.is_empty()
        || redirect_uri.chars().count() > REDIRECT_MAX
        || redirect_uri.contains(char::is_whitespace)
        || (!redirect_uri.starts_with("https://") && !redirect_uri.starts_with("http://"))
    {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_redirect",
            "callback URI phải là URL http(s), không khoảng trắng, tối đa 500 ký tự",
        ));
    }

    let secret_store = secret_store_of(&state)?;
    let snapshot = secret_store
        .snapshot()
        .map_err(|_| ApiFailure::internal())?;
    let (Some(id_slot), Some(secret_slot)) = (
        sibling_slot(&account.credential_env, "CLIENT_ID"),
        sibling_slot(&account.credential_env, "CLIENT_SECRET"),
    ) else {
        return Err(ApiFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "oauth_slot_invalid",
            "tên slot token của tài khoản không đúng định dạng",
        ));
    };
    // URL ủy quyền chỉ chứa client_id (public); secret chỉ được kiểm tra hiện
    // diện ở đây và đọc lại ở `complete` khi exchange — không bơm vào state.
    let Some(client_id) = snapshot.get(&id_slot) else {
        return Err(ApiFailure::new(
            StatusCode::CONFLICT,
            "oauth_client_missing",
            "tài khoản chưa có Client ID/Secret — nhập trong form thêm tài khoản trước",
        ));
    };
    if !snapshot.contains(&secret_slot) {
        return Err(ApiFailure::new(
            StatusCode::CONFLICT,
            "oauth_client_missing",
            "tài khoản chưa có Client ID/Secret — nhập trong form thêm tài khoản trước",
        ));
    }

    let state_value = random_state();
    let (verifier, challenge) = if profile.pkce {
        let (verifier, challenge) = pkce_pair();
        (verifier, Some(challenge))
    } else {
        (String::new(), None)
    };
    let authorize_url = build_authorize_url(
        &profile,
        client_id.expose_secret(),
        &redirect_uri,
        &state_value,
        challenge.as_deref(),
    );
    state
        .social_oauth
        .insert(
            state_value.clone(),
            PendingOauth {
                account_id: account.id,
                redirect_uri,
                verifier,
                expires_at: Instant::now() + PENDING_TTL,
            },
        )
        .await?;

    let audit = required_audit(&state)?;
    record_social_audit(
        &audit,
        &user_id,
        "social.oauth.start",
        &serde_json::json!({ "credential_env": account.credential_env, "platform": account.platform }),
    );
    Ok(Json(SocialOauthStartResponse {
        authorize_url,
        expires_in: PENDING_TTL.as_secs(),
    }))
}

/// `POST /api/social/oauth/complete` — dán callback, đổi code lấy token, ghi
/// `secrets.env` (admin + step-up).
pub(super) async fn social_oauth_complete(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Json(request): Json<SocialOauthCompleteRequest>,
) -> ApiResult<Json<SocialOauthCompleteResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;

    let accounts = state
        .store
        .list_social_accounts(false)
        .await
        .map_err(|_| ApiFailure::internal())?;
    let Some(account) = accounts
        .iter()
        .find(|account| account.id == request.account_id)
    else {
        return Err(ApiFailure::new(
            StatusCode::NOT_FOUND,
            "account_not_found",
            "không có tài khoản với id này",
        ));
    };
    let credential_env = account.credential_env.clone();
    let platform = account.platform.clone();
    let Some(profile) = oauth_profile(&platform) else {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "oauth_unsupported",
            format!("nền tảng `{platform}` chưa hỗ trợ kết nối OAuth trong UI"),
        ));
    };

    let callback = parse_callback(&request.callback_url)?;
    let Some(pending) = state.social_oauth.take(&callback.state).await else {
        return Err(ApiFailure::new(
            StatusCode::CONFLICT,
            "oauth_state_unknown",
            "phiên ủy quyền không tồn tại hoặc đã hết hạn — bấm Kết nối để bắt đầu lại",
        ));
    };
    if pending.account_id != request.account_id {
        return Err(ApiFailure::new(
            StatusCode::CONFLICT,
            "oauth_state_mismatch",
            "phiên ủy quyền thuộc tài khoản khác — bắt đầu lại cho đúng tài khoản",
        ));
    }

    let secret_store = secret_store_of(&state)?;
    let snapshot = secret_store
        .snapshot()
        .map_err(|_| ApiFailure::internal())?;
    let id_slot = sibling_slot(&credential_env, "CLIENT_ID").ok_or_else(|| {
        ApiFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "oauth_slot_invalid",
            "tên slot token không đúng định dạng",
        )
    })?;
    let secret_slot = sibling_slot(&credential_env, "CLIENT_SECRET").ok_or_else(|| {
        ApiFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "oauth_slot_invalid",
            "tên slot token không đúng định dạng",
        )
    })?;
    let client_id = snapshot.get(&id_slot).ok_or_else(|| {
        ApiFailure::new(
            StatusCode::CONFLICT,
            "oauth_client_missing",
            "tài khoản chưa có Client ID/Secret — nhập trong form thêm tài khoản trước",
        )
    })?;
    let client_secret = snapshot.get(&secret_slot).ok_or_else(|| {
        ApiFailure::new(
            StatusCode::CONFLICT,
            "oauth_client_missing",
            "tài khoản chưa có Client ID/Secret — nhập trong form thêm tài khoản trước",
        )
    })?;

    let payload = exchange_code(
        &state.social_oauth.http,
        &profile,
        client_id.expose_secret(),
        client_secret.expose_secret(),
        &callback.code,
        &pending.redirect_uri,
        if pending.verifier.is_empty() {
            None
        } else {
            Some(pending.verifier.as_str())
        },
    )
    .await
    .map_err(|error| {
        ApiFailure::new(
            StatusCode::BAD_GATEWAY,
            "oauth_exchange_failed",
            error.to_string(),
        )
    })?;

    write_token(&secret_store, &credential_env, &payload.access_token).map_err(|_| {
        ApiFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "secret_write_failed",
            "không ghi được token vào secrets.env",
        )
    })?;
    if let Some(refresh) = &payload.refresh_token
        && let Some(slot) = sibling_slot(&credential_env, "REFRESH")
    {
        let registry = SecretSlotRegistry::from_names(&[slot.as_str()]);
        secret_store
            .set(&registry, &slot, SecretString::from(refresh.clone()))
            .map_err(|_| {
                ApiFailure::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "secret_write_failed",
                    "đã ghi access token nhưng không ghi được refresh token",
                )
            })?;
    }

    let audit = required_audit(&state)?;
    record_social_audit(
        &audit,
        &user_id,
        "social.oauth.complete",
        &serde_json::json!({
            "credential_env": credential_env,
            "platform": platform,
            "has_refresh": payload.refresh_token.is_some(),
        }),
    );
    let scope = if payload.scope.is_empty() {
        profile.scope.to_string()
    } else {
        payload.scope
    };
    Ok(Json(SocialOauthCompleteResponse {
        scope,
        expires_in: payload.expires_in,
    }))
}

/// `POST /api/social/oauth/refresh` — làm mới access token từ refresh token đã
/// lưu (admin + step-up, ghi lại `secrets.env`). Dùng khi token hết hạn mà
/// không muốn đi lại luồng ủy quyền trình duyệt.
pub(super) async fn social_oauth_refresh(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Json(request): Json<SocialOauthRefreshRequest>,
) -> ApiResult<Json<SocialOauthRefreshResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;

    let accounts = state
        .store
        .list_social_accounts(false)
        .await
        .map_err(|_| ApiFailure::internal())?;
    let Some(account) = accounts
        .iter()
        .find(|account| account.id == request.account_id)
    else {
        return Err(ApiFailure::new(
            StatusCode::NOT_FOUND,
            "account_not_found",
            "không có tài khoản với id này",
        ));
    };
    let credential_env = account.credential_env.clone();
    let platform = account.platform.clone();
    let Some(profile) = oauth_profile(&platform) else {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "oauth_unsupported",
            format!("nền tảng `{platform}` chưa hỗ trợ kết nối OAuth trong UI"),
        ));
    };

    let secret_store = secret_store_of(&state)?;
    let snapshot = secret_store
        .snapshot()
        .map_err(|_| ApiFailure::internal())?;
    let id_slot = sibling_slot(&credential_env, "CLIENT_ID").ok_or_else(|| {
        ApiFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "oauth_slot_invalid",
            "tên slot token không đúng định dạng",
        )
    })?;
    let secret_slot = sibling_slot(&credential_env, "CLIENT_SECRET").ok_or_else(|| {
        ApiFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "oauth_slot_invalid",
            "tên slot token không đúng định dạng",
        )
    })?;
    let refresh_slot = sibling_slot(&credential_env, "REFRESH").ok_or_else(|| {
        ApiFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "oauth_slot_invalid",
            "tên slot token không đúng định dạng",
        )
    })?;
    let client_id = snapshot.get(&id_slot).ok_or_else(|| {
        ApiFailure::new(
            StatusCode::CONFLICT,
            "oauth_client_missing",
            "tài khoản chưa có Client ID/Secret — nhập trong form thêm tài khoản trước",
        )
    })?;
    let client_secret = snapshot.get(&secret_slot).ok_or_else(|| {
        ApiFailure::new(
            StatusCode::CONFLICT,
            "oauth_client_missing",
            "tài khoản chưa có Client ID/Secret — nhập trong form thêm tài khoản trước",
        )
    })?;
    let refresh_token = snapshot.get(&refresh_slot).ok_or_else(|| {
        ApiFailure::new(
            StatusCode::CONFLICT,
            "oauth_refresh_missing",
            "tài khoản chưa có refresh token — bấm Kết nối (OAuth) trước để cấp",
        )
    })?;

    let payload = refresh_access_token(
        &state.social_oauth.http,
        &profile,
        client_id.expose_secret(),
        client_secret.expose_secret(),
        refresh_token.expose_secret(),
    )
    .await
    .map_err(|error| {
        ApiFailure::new(
            StatusCode::BAD_GATEWAY,
            "oauth_refresh_failed",
            error.to_string(),
        )
    })?;

    write_token(&secret_store, &credential_env, &payload.access_token).map_err(|_| {
        ApiFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "secret_write_failed",
            "không ghi được token mới vào secrets.env",
        )
    })?;
    // Google không trả refresh token mới khi refresh (tái dùng slot cũ); X luân
    // phiên — chỉ ghi đè khi nền tảng trả về.
    let refresh_rotated = payload.refresh_token.is_some();
    if let Some(new_refresh) = &payload.refresh_token {
        let registry = SecretSlotRegistry::from_names(&[refresh_slot.as_str()]);
        secret_store
            .set(
                &registry,
                &refresh_slot,
                SecretString::from(new_refresh.clone()),
            )
            .map_err(|_| {
                ApiFailure::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "secret_write_failed",
                    "đã ghi access token mới nhưng không ghi được refresh token mới",
                )
            })?;
    }

    let audit = required_audit(&state)?;
    record_social_audit(
        &audit,
        &user_id,
        "social.oauth.refresh",
        &serde_json::json!({
            "credential_env": credential_env,
            "platform": platform,
            "refresh_rotated": refresh_rotated,
        }),
    );
    let scope = if payload.scope.is_empty() {
        profile.scope.to_string()
    } else {
        payload.scope
    };
    Ok(Json(SocialOauthRefreshResponse {
        scope,
        expires_in: payload.expires_in,
        refresh_rotated,
    }))
}

/// `GET /callback` — trang đích callback OAuth (M49.1): nền tảng (TikTok,
/// YouTube…) chuyển trình duyệt về URL này sau khi ủy quyền. Trang **không cần
/// đăng nhập** (redirect từ nền tảng không mang cookie Bean) và **không tự đổi
/// token** — ghi secret vẫn phải qua `POST /api/social/oauth/complete` (admin +
/// step-up mật khẩu, D19.5). Nhiệm vụ: hiện đúng URL cần dán kèm trạng thái
/// phiên chờ, thay cho 400/SPA khiến admin tưởng luồng hỏng.
///
/// Query lạ/thừa bị bỏ qua; mọi giá trị nền tảng trả về đều escape trước khi
/// render — đây là đầu vào không tin cậy (mục 12.3).
pub(super) async fn oauth_callback_page(
    State(state): State<WebState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    // Host header (browser / reverse proxy giữ nguyên) — không dùng extractor
    // `Host` của axum-extra vì đã deprecated.
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let pairs: HashMap<String, String> = uri
        .query()
        .map(|query| {
            url::form_urlencoded::parse(query.as_bytes())
                .map(|(key, value)| (key.into_owned(), value.into_owned()))
                .collect()
        })
        .unwrap_or_default();
    let display_url = display_callback_url(host, uri.path(), uri.query());

    let (tone, heading, body): (&str, &str, String) = if let Some(error) = pairs.get("error") {
        let mut detail = escape_html(error);
        if let Some(description) = pairs
            .get("error_description")
            .or_else(|| pairs.get("error_message"))
        {
            detail.push_str(" — ");
            detail.push_str(&escape_html(description));
        }
        (
            "tone-error",
            "Ủy quyền không thành công",
            format!(
                "<p>{detail}</p>\
                 <p>Quay lại Bean và bấm <strong>Kết nối</strong> lại để bắt đầu luồng mới.</p>"
            ),
        )
    } else if let (Some(_code), Some(state_value)) = (pairs.get("code"), pairs.get("state")) {
        if state.social_oauth.peek(state_value.trim()).await {
            (
                "tone-ok",
                "Đã nhận mã ủy quyền",
                format!(
                    "<p>Bước cuối: quay lại tab Bean đang đăng nhập → \
                     <strong>Cài đặt → Mạng xã hội</strong> → dán nguyên văn URL sau vào ô \
                     Callback, rồi nhập mật khẩu để hoàn tất.</p>\
                     {URL_BLOCK_PRE}<code>{display_url}</code>"
                ),
            )
        } else {
            (
                "tone-warn",
                "Không còn phiên chờ khớp",
                format!(
                    "<p>Phiên chờ callback hết hạn sau 10 phút, Bean đã khởi động lại, \
                     hoặc URL này đã được dùng. Bấm <strong>Kết nối</strong> lại trong Bean \
                     rồi thử lại.</p>\
                     {URL_BLOCK_PRE}<code>{display_url}</code>"
                ),
            )
        }
    } else {
        (
            "tone-info",
            "Đây là đường callback OAuth của Bean",
            "<p>Luồng kết nối tài khoản bắt đầu từ Bean: \
             <strong>Cài đặt → Mạng xã hội → Kết nối</strong>. \
             Sau khi ủy quyền trên nền tảng, trình duyệt sẽ trở về đúng URL này.</p>"
                .into(),
        )
    };

    Html(format!(
        "<!doctype html>\
         <html lang=\"vi\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>Bean — Callback OAuth</title>\
         <style>\
         :root {{ color-scheme: light dark; }}\
         body {{ margin: 0; min-height: 100svh; display: grid; place-items: center; \
         font: 16px/1.6 system-ui, -apple-system, sans-serif; \
         background: #1c1c1e; color: #f2f2f7; }}\
         main {{ max-width: 40rem; padding: 2rem 1.25rem; }}\
         h1 {{ font-size: 1.25rem; }}\
         .tone-ok h1 {{ color: #30d158; }}\
         .tone-warn h1 {{ color: #ff9f0a; }}\
         .tone-error h1 {{ color: #ff453a; }}\
         code {{ display: block; margin: 0.75rem 0 0; padding: 0.75rem; \
         border-radius: 8px; background: #2c2c2e; word-break: break-all; \
         user-select: all; }}\
         @media (prefers-color-scheme: light) {{ \
         body {{ background: #f2f2f7; color: #1c1c1e; }} \
         code {{ background: #e5e5ea; }} }}\
         </style></head>\
         <body><main class=\"{tone}\"><h1>{heading}</h1>{body}</main></body></html>"
    ))
    .into_response()
}

/// Khối mở của phần hiển thị URL cần dán — dùng chung giữa nhánh thành công
/// và nhánh hết hạn (đóng bằng `</code>` trong template).
const URL_BLOCK_PRE: &str = "<p style=\"margin-bottom:0\">URL cần dán vào Bean:</p>";

/// URL tuyệt đối hiển thị trên trang callback: scheme đoán theo host (IP/
/// localhost ⇒ `http`, domain thật ⇒ `https` — callback đăng ký ở developer
/// portal hầu như luôn là https), host lấy từ header `Host` nên khớp thanh
/// địa chỉ của trình duyệt kể cả khi bean nằm sau reverse proxy. Thiếu host
/// (hiếm) thì hiển thị path+query — vẫn đủ cho `parse_callback` ở complete.
fn display_callback_url(host: &str, path: &str, query: Option<&str>) -> String {
    let tail = match query {
        Some(query) => format!("{path}?{query}"),
        None => path.to_string(),
    };
    if host.is_empty() {
        return tail;
    }
    let host_core = host
        .rsplit_once(':')
        .filter(|(_, port)| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()))
        .map_or(host, |(addr, _)| addr);
    let is_local = host_core == "localhost" || host_core.parse::<std::net::IpAddr>().is_ok();
    let scheme = if is_local { "http" } else { "https" };
    format!("{scheme}://{host}{tail}")
}

/// Escape HTML cho mọi giá trị lấy từ query của nền tảng (đầu vào không tin cậy).
fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// `code` + `state` từ URL callback; nền tảng trả lỗi ủy quyền ⇒ lỗi rõ ràng.
fn parse_callback(callback_url: &str) -> Result<CallbackParts, ApiFailure> {
    let invalid = || {
        ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "oauth_callback_invalid",
            "URL callback không có `?code=...&state=...` — dán nguyên văn URL trên thanh địa chỉ",
        )
    };
    let url = url::Url::parse(callback_url.trim()).map_err(|_| invalid())?;
    let mut code: Option<String> = None;
    let mut state: Option<String> = None;
    let mut platform_error: Option<String> = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "code" => code = Some(value.into_owned()),
            "state" => state = Some(value.into_owned()),
            "error" | "error_description" | "error_message" => {
                // Nền tảng từ chối ủy quyền — dội lại đúng nguyên văn để admin đọc.
                let entry = platform_error.get_or_insert_with(String::new);
                if !entry.is_empty() {
                    entry.push_str(" — ");
                }
                entry.push_str(&value);
            }
            _ => {}
        }
    }
    if let Some(detail) = platform_error {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "oauth_denied",
            format!("nền tảng từ chối ủy quyền: {detail}"),
        ));
    }
    let code = code.ok_or_else(invalid)?;
    let state = state.ok_or_else(invalid)?;
    Ok(CallbackParts { code, state })
}

struct CallbackParts {
    code: String,
    state: String,
}

#[cfg(test)]
mod tests {
    // Test module: unwrap/expect/panic được phép — cùng quy ước với tests/.
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    #[test]
    fn parse_callback_reads_code_state_and_rejects_error() {
        let parts = parse_callback("https://example.com/callback?code=abc&state=st1&ignored=1")
            .expect("parses");
        assert_eq!(parts.code, "abc");
        assert_eq!(parts.state, "st1");

        let error = parse_callback(
            "https://example.com/callback?error=access_denied&error_description=nope&state=st1",
        )
        .err()
        .expect("error param must fail");
        assert!(error.message.contains("access_denied"));

        assert!(parse_callback("https://example.com/callback").is_err());
        assert!(parse_callback("không phải URL").is_err());
    }

    #[tokio::test]
    async fn pending_sessions_single_use_and_expiry() {
        let sessions = OauthSessions::new();
        sessions
            .insert(
                "s1".into(),
                PendingOauth {
                    account_id: 1,
                    redirect_uri: "https://example.com/cb".into(),
                    verifier: String::new(),
                    expires_at: Instant::now() + Duration::from_secs(60),
                },
            )
            .await
            .expect("insert");
        assert!(sessions.take("s1").await.is_some());
        assert!(sessions.take("s1").await.is_none(), "single use");

        sessions
            .insert(
                "s2".into(),
                PendingOauth {
                    account_id: 1,
                    redirect_uri: "https://example.com/cb".into(),
                    verifier: String::new(),
                    expires_at: Instant::now() - Duration::from_secs(1),
                },
            )
            .await
            .expect("insert expired");
        assert!(sessions.take("s2").await.is_none(), "hết hạn bị bỏ");
    }

    /// `peek` chỉ đọc: khớp phiên còn hạn ⇒ true, hết hạn/lạ ⇒ false, và KHÔNG
    /// tiêu thụ (take sau peek vẫn lấy được) — trang callback không làm hỏng
    /// bước complete.
    #[tokio::test]
    async fn peek_reports_without_consuming() {
        let sessions = OauthSessions::new();
        sessions
            .insert(
                "live".into(),
                PendingOauth {
                    account_id: 1,
                    redirect_uri: "https://example.com/cb".into(),
                    verifier: String::new(),
                    expires_at: Instant::now() + Duration::from_secs(60),
                },
            )
            .await
            .expect("insert");
        assert!(sessions.peek("live").await);
        assert!(
            sessions.take("live").await.is_some(),
            "peek không được xoá phiên"
        );
        assert!(!sessions.peek("live").await);
        assert!(!sessions.peek("lạ").await);
    }

    #[test]
    fn escape_html_neutralizes_markup() {
        assert_eq!(
            escape_html("<script>alert(1)</script> & \"x\" 'y'").as_str(),
            "&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;x&quot; &#39;y&#39;"
        );
    }

    #[test]
    fn display_callback_url_guesses_scheme_and_keeps_query() {
        assert_eq!(
            display_callback_url("blackbean.io.vn", "/callback", Some("code=c&state=s")),
            "https://blackbean.io.vn/callback?code=c&state=s"
        );
        // Host kèm port: port không đổi scheme, chỉ loại khi đoán.
        assert_eq!(
            display_callback_url("127.0.0.1:7878", "/callback", Some("code=c")),
            "http://127.0.0.1:7878/callback?code=c"
        );
        assert_eq!(
            display_callback_url("localhost", "/callback", None),
            "http://localhost/callback"
        );
        // Thiếu Host (hiếm) — vẫn trả path+query đủ cho parse_callback.
        assert_eq!(
            display_callback_url("", "/callback", Some("code=c")),
            "/callback?code=c"
        );
    }
}
