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
use bean_settings::{SecretSlotRegistry, SecretSnapshot};
use bean_types::rbac::is_social_platform;

use crate::api_types::{
    SocialAccountCreateRequest, SocialAccountDto, SocialAccountMutationResponse,
    SocialAccountPatchRequest, SocialAccountsListResponse, SocialDeleteResponse,
    SocialTiktokCreatorInfoResponse,
};

use super::rest_settings::{peer_ip, require_admin, required_audit, secret_store_of, step_up};
use super::social_slots::{
    new_credential_env, set_or_remove_slot, sibling_slot, validate_client_field,
    write_client_slots, write_token,
};
use super::{ApiFailure, ApiResult, WebState, require_user};

/// (D52.1) Map lỗi của `PublishClient` sang phản hồi REST an toàn: token/HTTP
/// được redact sẵn trong `PublishError`, chỉ chuyển đúng mã trạng thái.
fn creator_info_error(error: bean_marketing::PublishError) -> ApiFailure {
    use bean_marketing::PublishError;
    match &error {
        PublishError::AccountNotFound(_) => ApiFailure::new(
            StatusCode::NOT_FOUND,
            "account_not_found",
            error.to_string(),
        ),
        PublishError::CreatorInfoUnsupported { .. } => ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "creator_info_unsupported",
            error.to_string(),
        ),
        PublishError::MissingToken(_) => {
            ApiFailure::new(StatusCode::CONFLICT, "missing_token", error.to_string())
        }
        PublishError::NotConfigured => ApiFailure::new(
            StatusCode::NOT_FOUND,
            "marketing_disabled",
            "marketing đang tắt hoặc chưa cấu hình",
        ),
        _ => ApiFailure::new(StatusCode::BAD_GATEWAY, "upstream", error.to_string()),
    }
}

/// (D52.1) `GET /api/social/accounts/:id/tiktok-creator-info` — hỏi creator-info
/// TikTok để dựng form đăng đúng UX bắt buộc của app review (nickname, privacy
/// options, toggles bị khoá, thời lượng tối đa). Chỉ đọc, không đổi dữ liệu ⇒
/// admin, không step-up (giống `social_oauth_start`).
pub(super) async fn social_tiktok_creator_info(
    State(state): State<WebState>,
    jar: CookieJar,
    Path(id): Path<i64>,
) -> ApiResult<Json<SocialTiktokCreatorInfoResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    let Some(client) = state.marketing.as_ref() else {
        return Err(ApiFailure::new(
            StatusCode::NOT_FOUND,
            "marketing_disabled",
            "marketing đang tắt",
        ));
    };
    let info = client
        .tiktok_creator_info(id)
        .await
        .map_err(creator_info_error)?;
    Ok(Json(SocialTiktokCreatorInfoResponse {
        creator_username: info.creator_username,
        creator_nickname: info.creator_nickname,
        privacy_level_options: info.privacy_level_options,
        comment_disabled: info.comment_disabled,
        duet_disabled: info.duet_disabled,
        stitch_disabled: info.stitch_disabled,
        max_video_post_duration_sec: info.max_video_post_duration_sec,
    }))
}

/// Chuẩn hoá handle: trim và bỏ `@` đầu dòng — handle được lưu **không có `@`**
/// (Facebook dùng nó làm page ID trong URL publish, không thể chứa `@`), mọi nơi
/// hiển thị (UI, `social_accounts_list`) tự thêm `@`. Không chuẩn hoá thì UI in
/// `@@handle` khi người dùng gõ `@handle` vào form.
#[must_use]
fn normalize_handle(value: &str) -> String {
    value.trim().trim_start_matches('@').to_string()
}

/// Trần ký tự cho metadata — chặn rác, không phải giới hạn nghiệp vụ.
const LABEL_MAX: usize = 120;
const HANDLE_MAX: usize = 120;
const NOTES_MAX: usize = 500;
const ENDPOINT_MAX: usize = 500;
/// Trần cho Client ID/Secret OAuth (app id Facebook ~16 số, X ~20–40 ký tự).
const CLIENT_ID_MAX: usize = 512;
const CLIENT_SECRET_MAX: usize = 512;
/// Token OAuth truy cập dài nhất trông reasonable (JWT của YouTube ~150 ký tự,
/// chừa dư cho định dạng sau này); quá dài gần như chắc chắn là dán nhầm.
const TOKEN_MAX: usize = 4096;
/// Số lần thử lại khi `credential_env` trùng (xác suất cực thấp — 8 hex ngẫu nhiên).
const ENV_NAME_RETRIES: usize = 3;

/// Dựng DTO — bản ghi store không có secret; cờ `has_token`/`has_client` tra
/// từ một snapshot của `secrets.env` (đọc một lần cho cả danh sách).
#[must_use]
fn account_dto(account: SocialAccount, snapshot: &SecretSnapshot) -> SocialAccountDto {
    let (has_token, has_client) = secret_flags(snapshot, &account.credential_env);
    SocialAccountDto {
        id: account.id,
        platform: account.platform,
        label: account.label,
        handle: account.handle,
        credential_env: account.credential_env,
        endpoint: account.endpoint,
        notes: account.notes,
        enabled: account.enabled,
        has_token,
        has_client,
        created_at: account.created_at,
        updated_at: account.updated_at,
    }
}

/// Cờ hiện diện secret của một tài khoản: token và cặp Client ID/Secret.
#[must_use]
fn secret_flags(snapshot: &SecretSnapshot, credential_env: &str) -> (bool, bool) {
    let has_token = snapshot.contains(credential_env);
    let has_client = match (
        sibling_slot(credential_env, "CLIENT_ID"),
        sibling_slot(credential_env, "CLIENT_SECRET"),
    ) {
        (Some(id_slot), Some(secret_slot)) => {
            snapshot.contains(&id_slot) && snapshot.contains(&secret_slot)
        }
        _ => false,
    };
    (has_token, has_client)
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
    let secret_store = secret_store_of(&state)?;
    let snapshot = secret_store
        .snapshot()
        .map_err(|_| ApiFailure::internal())?;
    Ok(Json(SocialAccountsListResponse {
        accounts: accounts
            .into_iter()
            .map(|account| account_dto(account, &snapshot))
            .collect(),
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
    let client_id = request.client_id.trim().to_string();
    let client_secret = request.client_secret.trim().to_string();
    if label.is_empty() || label.chars().count() > LABEL_MAX {
        return Err(invalid_field("label", LABEL_MAX));
    }
    let handle = normalize_handle(&request.handle);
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
    // Token rỗng là hợp lệ: tài khoản tạo trước, kết nối OAuth sau từ danh sách.
    if token.chars().count() > TOKEN_MAX {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_token",
            "token tối đa 4096 ký tự",
        ));
    }
    validate_client_field("client_id", &client_id, CLIENT_ID_MAX)?;
    validate_client_field("client_secret", &client_secret, CLIENT_SECRET_MAX)?;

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

    // Ghi secret vào secrets.env; lỗi ⇒ xoá hàng vừa tạo (hành động bù).
    let mut wrote_slots: Vec<String> = Vec::new();
    if !token.is_empty() {
        if let Err(error) = write_token(&secret_store, &credential_env, &token) {
            tracing::error!(error = %error, "ghi token tài khoản social thất bại — xoá hàng vừa tạo");
            let _ = state.store.delete_social_account(account.id).await;
            return Err(ApiFailure::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "secret_write_failed",
                "không ghi được token vào secrets.env — tài khoản chưa được tạo",
            ));
        }
        wrote_slots.push(credential_env.clone());
    }
    if (!client_id.is_empty() || !client_secret.is_empty())
        && let Err(error) =
            write_client_slots(&secret_store, &credential_env, &client_id, &client_secret)
    {
        tracing::error!(error = %error, "ghi client OAuth của tài khoản social thất bại — xoá hàng vừa tạo");
        let _ = state.store.delete_social_account(account.id).await;
        for slot in &wrote_slots {
            let _ = secret_store.remove(&SecretSlotRegistry::from_names(&[slot.as_str()]), slot);
        }
        return Err(ApiFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "secret_write_failed",
            "không ghi được Client ID/Secret vào secrets.env — tài khoản chưa được tạo",
        ));
    }

    let audit = required_audit(&state)?;
    record_social_audit(
        &audit,
        &user_id,
        "social.account.create",
        &serde_json::json!({
            "platform": platform,
            "credential_env": credential_env,
            "has_token": !token.is_empty(),
            "has_client": !client_id.is_empty() && !client_secret.is_empty(),
        }),
    );
    let snapshot = secret_store
        .snapshot()
        .map_err(|_| ApiFailure::internal())?;
    Ok((
        StatusCode::CREATED,
        Json(SocialAccountMutationResponse {
            account: account_dto(account, &snapshot),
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
            let value = normalize_handle(value);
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
    // Chuỗi rỗng = xoá slot (chủ ý), nên chỉ chặn quá dài / khoảng trắng.
    if let Some(client_id) = &request.client_id {
        validate_client_field("client_id", client_id.trim(), CLIENT_ID_MAX)?;
    }
    if let Some(client_secret) = &request.client_secret {
        validate_client_field("client_secret", client_secret.trim(), CLIENT_SECRET_MAX)?;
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

    if request.token.is_some() || request.client_id.is_some() || request.client_secret.is_some() {
        let secret_store = secret_store_of(&state)?;
        if let Some(token) = &request.token
            && let Err(error) = write_token(&secret_store, &credential_env, token.trim())
        {
            tracing::error!(error = %error, "ghi đè token social thất bại");
            return Err(ApiFailure::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "secret_write_failed",
                "không ghi được token mới vào secrets.env — metadata đã lưu, token giữ nguyên giá trị cũ",
            ));
        }
        // Rỗng = xoá slot chủ ý; `None` = giữ nguyên.
        for (value, suffix) in [
            (request.client_id.as_deref().map(str::trim), "CLIENT_ID"),
            (
                request.client_secret.as_deref().map(str::trim),
                "CLIENT_SECRET",
            ),
        ] {
            let Some(value) = value else { continue };
            if let Err(error) = set_or_remove_slot(&secret_store, &credential_env, suffix, value) {
                tracing::error!(error = %error, slot = suffix, "ghi slot client OAuth social thất bại");
                return Err(ApiFailure::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "secret_write_failed",
                    "không ghi được Client ID/Secret vào secrets.env — metadata đã lưu, giá trị cũ giữ nguyên",
                ));
            }
        }
    }

    let audit = required_audit(&state)?;
    record_social_audit(
        &audit,
        &user_id,
        "social.account.update",
        &serde_json::json!({
            "credential_env": credential_env,
            "token_changed": request.token.is_some(),
            "client_changed": request.client_id.is_some() || request.client_secret.is_some(),
        }),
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
    let secret_store = secret_store_of(&state)?;
    let snapshot = secret_store
        .snapshot()
        .map_err(|_| ApiFailure::internal())?;
    Ok(Json(SocialAccountMutationResponse {
        account: account_dto(account, &snapshot),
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

    // Xoá token + client OAuth + refresh token khỏi secrets.env; biến chưa
    // từng có giá trị là điều thường (tài khoản tạo xong chưa kết nối) —
    // không coi là lỗi. Sót lại biến là rác khó truy vết sau khi mất tài khoản.
    let secret_store = secret_store_of(&state)?;
    let mut names: Vec<String> = vec![credential_env.clone()];
    for suffix in ["CLIENT_ID", "CLIENT_SECRET", "REFRESH"] {
        if let Some(slot) = sibling_slot(&credential_env, suffix) {
            names.push(slot);
        }
    }
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let registry = SecretSlotRegistry::from_names(&name_refs);
    for name in &names {
        if let Err(error) = secret_store.remove(&registry, name) {
            tracing::warn!(error = %error, slot = %name, "xoá slot social khỏi secrets.env thất bại");
        }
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

#[cfg(test)]
mod tests {
    use super::normalize_handle;

    #[test]
    fn normalize_handle_strips_leading_at_and_whitespace() {
        // Người dùng hay gõ `@handle` vào form (placeholder gợi ý vậy) — lưu phải
        // là `handle` để UI và tool `social_accounts_list` không in `@@`.
        assert_eq!(normalize_handle(" @blackbean_vn "), "blackbean_vn");
        assert_eq!(normalize_handle("@@double"), "double");
        // Page ID (Facebook) đi qua nguyên vẹn — không có `@` để bỏ.
        assert_eq!(normalize_handle("123456789"), "123456789");
        assert_eq!(normalize_handle("   "), "");
    }
}
