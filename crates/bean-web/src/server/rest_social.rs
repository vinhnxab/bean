//! REST sổ tài khoản mạng xã hội (M37, domain marketing).
//!
//! # Ranh giới bảo mật
//!
//! * Token truy cập của tài khoản là **secret**: chỉ đi qua request đúng một
//!   lần, được ghi vào `secrets.env` (M29 — kho secret duy nhất) qua
//!   [`bean_settings::SecretStore`]; giá trị không bao giờ log, audit hay trả
//!   lại client — `GET` chỉ trả cờ và **tên biến** (`credential_env`).
//! * Mọi mutation là admin + step-up mật khẩu (đối xứng `PUT /api/secrets`,
//!   D19.5): thêm/sửa token là thay đổi bề mặt vận hành, người dùng thật phải
//!   chứng minh mình đang ngồi đây.
//! * Xoá tài khoản cũng xoá token khỏi `secrets.env` — còn sót biến là rác khó
//!   truy vết sau khi tài khoản đã mất.
//!
//! # Thứ tự ghi khi tạo
//!
//! DB trước, secret sau; ghi secret lỗi ⇒ xoá hàng vừa tạo (hành động bù) để
//! không có tài khoản "ma" trỏ tới biến không tồn tại. Token chưa kịp ghi trong
//! khoảnh khắc đó chỉ làm publish nhận thông báo "chưa có token" — an toàn.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use bean_memory::{NewSocialAccount, SocialAccount, SocialAccountPatch};
use bean_security::{AuditLog, entry_now};
use bean_settings::{SecretSlotRegistry, SecretStore};
use bean_types::rbac::is_social_platform;
use secrecy::SecretString;

use crate::api_types::{
    SocialAccountCreateRequest, SocialAccountDto, SocialAccountMutationResponse,
    SocialAccountPatchRequest, SocialAccountsListResponse, SocialDeleteResponse,
};

use super::rest_settings::{peer_ip, require_admin, required_audit, secret_store_of, step_up};
use super::{ApiFailure, ApiResult, WebState, require_user};

/// Trần ký tự cho metadata — chặn rác, không phải giới hạn nghiệp vụ.
const LABEL_MAX: usize = 120;
const HANDLE_MAX: usize = 120;
const NOTES_MAX: usize = 500;
const ENDPOINT_MAX: usize = 500;
/// Token OAuth truy cập dài nhất trông reasonable (JWT của YouTube ~150 ký tự,
/// chừa dư cho định dạng sau này); quá dài gần như chắc chắn là dán nhầm.
const TOKEN_MAX: usize = 4096;
/// Số lần thử lại khi `credential_env` trùng (xác suất cực thấp — 8 hex ngẫu nhiên).
const ENV_NAME_RETRIES: usize = 3;

/// Dựng DTO — bản ghi store không có secret nên map thẳng.
#[must_use]
fn account_dto(account: SocialAccount) -> SocialAccountDto {
    SocialAccountDto {
        id: account.id,
        platform: account.platform,
        label: account.label,
        handle: account.handle,
        credential_env: account.credential_env,
        endpoint: account.endpoint,
        notes: account.notes,
        enabled: account.enabled,
        created_at: account.created_at,
        updated_at: account.updated_at,
    }
}

/// `GET /api/social/accounts` — toàn bộ tài khoản (kể cả đang tắt). Không có
/// secret nào trong payload nên mọi user đã đăng nhập xem được.
pub(super) async fn social_accounts_list(
    State(state): State<WebState>,
    jar: CookieJar,
) -> ApiResult<Json<SocialAccountsListResponse>> {
    require_user(&state, &jar).await?;
    let accounts = state
        .store
        .list_social_accounts(false)
        .await
        .map_err(|_| ApiFailure::internal())?;
    Ok(Json(SocialAccountsListResponse {
        accounts: accounts.into_iter().map(account_dto).collect(),
    }))
}

/// `POST /api/social/accounts` — thêm tài khoản (admin + step-up).
pub(super) async fn social_account_create(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Json(request): Json<SocialAccountCreateRequest>,
) -> ApiResult<(StatusCode, Json<SocialAccountMutationResponse>)> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;

    let platform = request.platform.trim().to_ascii_lowercase();
    if !is_social_platform(&platform) {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_platform",
            format!(
                "platform chỉ nhận một trong: {:?}",
                bean_types::rbac::SOCIAL_PLATFORMS
            ),
        ));
    }
    let label = request.label.trim().to_string();
    let token = request.token.trim().to_string();
    if label.is_empty() || label.chars().count() > LABEL_MAX {
        return Err(invalid_field("label", LABEL_MAX));
    }
    let handle = request.handle.trim().to_string();
    if handle.chars().count() > HANDLE_MAX {
        return Err(invalid_field("handle", HANDLE_MAX));
    }
    let notes = request.notes.trim().to_string();
    if notes.chars().count() > NOTES_MAX {
        return Err(invalid_field("notes", NOTES_MAX));
    }
    let endpoint = request.endpoint.trim().to_string();
    if !endpoint.is_empty()
        && (!endpoint.starts_with("http://") && !endpoint.starts_with("https://")
            || endpoint.chars().count() > ENDPOINT_MAX
            || endpoint.contains(char::is_whitespace))
    {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_endpoint",
            "endpoint phải là URL http(s) không chứa khoảng trắng",
        ));
    }
    if token.is_empty() || token.chars().count() > TOKEN_MAX {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_token",
            "token không được rỗng và tối đa 4096 ký tự",
        ));
    }

    // Tạo hàng trong DB với `credential_env` ngẫu nhiên; trùng tên (rất hiếm)
    // thì thử lại với suffix mới.
    let secret_store = secret_store_of(&state)?;
    let mut created = None;
    for _ in 0..ENV_NAME_RETRIES {
        let credential_env = new_credential_env(&platform);
        let new_account = NewSocialAccount {
            platform: platform.clone(),
            label: label.clone(),
            handle: handle.clone(),
            credential_env: credential_env.clone(),
            endpoint: endpoint.clone(),
            notes: notes.clone(),
        };
        match state.store.create_social_account(&new_account).await {
            Ok(account) => {
                created = Some((account, credential_env));
                break;
            }
            Err(bean_memory::StoreError::DatabaseError(message))
                if message.contains("duplicate key") =>
            {
                continue;
            }
            Err(_) => return Err(ApiFailure::internal()),
        }
    }
    let Some((account, credential_env)) = created else {
        return Err(ApiFailure::internal());
    };

    // Ghi token vào secrets.env; lỗi ⇒ xoá hàng vừa tạo (hành động bù).
    if let Err(error) = write_token(&secret_store, &credential_env, &token) {
        tracing::error!(error = %error, "ghi token tài khoản social thất bại — xoá hàng vừa tạo");
        let _ = state.store.delete_social_account(account.id).await;
        return Err(ApiFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "secret_write_failed",
            "không ghi được token vào secrets.env — tài khoản chưa được tạo",
        ));
    }

    let audit = required_audit(&state)?;
    record_social_audit(
        &audit,
        &user_id,
        "social.account.create",
        &serde_json::json!({ "platform": platform, "credential_env": credential_env }),
    );
    Ok((
        StatusCode::CREATED,
        Json(SocialAccountMutationResponse {
            account: account_dto(account),
        }),
    ))
}

/// `PATCH /api/social/accounts/:id` — sửa metadata/tật bật; `token` có mặt ⇒
/// ghi đè token hiện tại.
pub(super) async fn social_account_patch(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(request): Json<SocialAccountPatchRequest>,
) -> ApiResult<Json<SocialAccountMutationResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;

    let label = match &request.label {
        Some(value) => {
            let value = value.trim().to_string();
            if value.is_empty() || value.chars().count() > LABEL_MAX {
                return Err(invalid_field("label", LABEL_MAX));
            }
            Some(value)
        }
        None => None,
    };
    let handle = match &request.handle {
        Some(value) => {
            let value = value.trim().to_string();
            if value.chars().count() > HANDLE_MAX {
                return Err(invalid_field("handle", HANDLE_MAX));
            }
            Some(value)
        }
        None => None,
    };
    let notes = match &request.notes {
        Some(value) => {
            let value = value.trim().to_string();
            if value.chars().count() > NOTES_MAX {
                return Err(invalid_field("notes", NOTES_MAX));
            }
            Some(value)
        }
        None => None,
    };
    let endpoint = match &request.endpoint {
        Some(value) => {
            let value = value.trim().to_string();
            if !value.is_empty()
                && (!value.starts_with("http://") && !value.starts_with("https://")
                    || value.chars().count() > ENDPOINT_MAX
                    || value.contains(char::is_whitespace))
            {
                return Err(ApiFailure::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "invalid_endpoint",
                    "endpoint phải là URL http(s) không chứa khoảng trắng",
                ));
            }
            Some(value)
        }
        None => None,
    };
    if let Some(token) = &request.token {
        let token = token.trim();
        if token.is_empty() || token.chars().count() > TOKEN_MAX {
            return Err(ApiFailure::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_token",
                "token không được rỗng và tối đa 4096 ký tự",
            ));
        }
    }

    let accounts = state
        .store
        .list_social_accounts(false)
        .await
        .map_err(|_| ApiFailure::internal())?;
    let Some(existing) = accounts.iter().find(|account| account.id == id) else {
        return Err(ApiFailure::new(
            StatusCode::NOT_FOUND,
            "account_not_found",
            "không có tài khoản với id này",
        ));
    };
    let credential_env = existing.credential_env.clone();

    let patch = SocialAccountPatch {
        label,
        handle,
        endpoint,
        notes,
        enabled: request.enabled,
    };
    let updated = state
        .store
        .update_social_account(id, &patch)
        .await
        .map_err(|_| ApiFailure::internal())?;
    if !updated {
        return Err(ApiFailure::new(
            StatusCode::NOT_FOUND,
            "account_not_found",
            "không có tài khoản với id này",
        ));
    }

    if let Some(token) = &request.token {
        let secret_store = secret_store_of(&state)?;
        if let Err(error) = write_token(&secret_store, &credential_env, token.trim()) {
            tracing::error!(error = %error, "ghi đè token social thất bại");
            return Err(ApiFailure::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "secret_write_failed",
                "không ghi được token mới vào secrets.env — metadata đã lưu, token giữ nguyên giá trị cũ",
            ));
        }
    }

    let audit = required_audit(&state)?;
    record_social_audit(
        &audit,
        &user_id,
        "social.account.update",
        &serde_json::json!({ "credential_env": credential_env, "token_changed": request.token.is_some() }),
    );

    let accounts = state
        .store
        .list_social_accounts(false)
        .await
        .map_err(|_| ApiFailure::internal())?;
    let account = accounts
        .into_iter()
        .find(|account| account.id == id)
        .ok_or_else(ApiFailure::internal)?;
    Ok(Json(SocialAccountMutationResponse {
        account: account_dto(account),
    }))
}

/// `DELETE /api/social/accounts/:id` — xoá tài khoản (và token) sau step-up.
pub(super) async fn social_account_delete(
    State(state): State<WebState>,
    peer: Option<axum::Extension<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(request): Json<crate::api_types::SocialAccountDeleteRequest>,
) -> ApiResult<Json<SocialDeleteResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;

    let accounts = state
        .store
        .list_social_accounts(false)
        .await
        .map_err(|_| ApiFailure::internal())?;
    let Some(existing) = accounts.iter().find(|account| account.id == id) else {
        return Err(ApiFailure::new(
            StatusCode::NOT_FOUND,
            "account_not_found",
            "không có tài khoản với id này",
        ));
    };
    let credential_env = existing.credential_env.clone();

    let deleted = state
        .store
        .delete_social_account(id)
        .await
        .map_err(|_| ApiFailure::internal())?;
    if !deleted {
        return Err(ApiFailure::new(
            StatusCode::NOT_FOUND,
            "account_not_found",
            "không có tài khoản với id này",
        ));
    }

    // Xoá token khỏi secrets.env; biến chưa từng có giá trị là điều thường
    // (tài khoản mới tạo chưa dán token) — không coi là lỗi.
    let secret_store = secret_store_of(&state)?;
    let registry = SecretSlotRegistry::from_names(&[credential_env.as_str()]);
    if let Err(error) = secret_store.remove(&registry, &credential_env) {
        tracing::warn!(error = %error, "xoá token social khỏi secrets.env thất bại");
    }

    let audit = required_audit(&state)?;
    record_social_audit(
        &audit,
        &user_id,
        "social.account.delete",
        &serde_json::json!({ "credential_env": credential_env }),
    );
    Ok(Json(SocialDeleteResponse { ok: true }))
}

/// Sinh tên biến token mới: `BEAN_SOCIAL_<PLATFORM>_<8 hex>_TOKEN`.
fn new_credential_env(platform: &str) -> String {
    let mut bytes = [0_u8; 4];
    let _ = getrandom::fill(&mut bytes);
    let mut suffix = String::with_capacity(8);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut suffix, "{byte:02x}");
    }
    format!(
        "BEAN_SOCIAL_{}_{suffix}_TOKEN",
        platform.to_ascii_uppercase()
    )
    .to_ascii_uppercase()
}

/// Ghi token vào `secrets.env` qua registry tường minh một tên — cùng cách M29
/// dùng cho key profile LLM mới (tên sinh ra chưa có trong `bean.toml`).
fn write_token(
    store: &SecretStore,
    credential_env: &str,
    token: &str,
) -> Result<(), bean_settings::SettingsError> {
    let registry = SecretSlotRegistry::from_names(&[credential_env]);
    store.set(
        &registry,
        credential_env,
        SecretString::from(token.to_string()),
    )
}

fn invalid_field(field: &str, max: usize) -> ApiFailure {
    ApiFailure::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_field",
        format!("`{field}` không được rỗng và tối đa {max} ký tự"),
    )
}

/// Audit mutation social — chỉ tên biến + platform, không giá trị token.
pub(super) fn record_social_audit(
    audit: &AuditLog,
    user_id: &str,
    event: &'static str,
    details: &serde_json::Value,
) {
    let mut entry = entry_now(0, "web", event, details);
    entry.ok = Some(true);
    entry.decision = "allow";
    entry.decided_by = user_id.to_string();
    if let Err(error) = audit.record(&entry) {
        tracing::warn!(error = %error, "không ghi được audit social");
    }
}
