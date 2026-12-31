//! Slot secret của sổ tài khoản MXH (M37, domain marketing) — lớp persist vào
//! `secrets.env`, tách khỏi handler để giữ ranh giới nghiệp vụ rõ ràng.
//!
//! Tên biến sinh theo nhóm: `BEAN_SOCIAL_<PLATFORM>_<8 hex>_<ĐUÔI>` với đuôi
//! `TOKEN` (chính) và `CLIENT_ID`/`CLIENT_SECRET`/`REFRESH` (slot anh em, xem
//! [`sibling_slot`]). Mọi ghi/xoá đi qua [`SecretSlotRegistry`] tường minh theo
//! đúng cách M29 làm với key profile LLM.

use axum::http::StatusCode;
use bean_settings::{SecretSlotRegistry, SecretStore};
use secrecy::SecretString;

use super::ApiFailure;

/// Tên slot cùng nhóm với token: `BEAN_SOCIAL_X_ABC12345_TOKEN` + đuôi
/// `CLIENT_ID`/`CLIENT_SECRET`/`REFRESH` → biến của cùng tài khoản. Trả `None`
/// khi tên không đuôi `_TOKEN` (không xảy ra với tên do [`new_credential_env`]
/// sinh, nhưng cứ phòng thủ thay vì `expect`).
#[must_use]
pub(super) fn sibling_slot(credential_env: &str, suffix: &str) -> Option<String> {
    let prefix = credential_env.strip_suffix("_TOKEN")?;
    Some(format!("{prefix}_{suffix}"))
}

/// Sinh tên biến token mới: `BEAN_SOCIAL_<PLATFORM>_<8 hex>_TOKEN`.
pub(super) fn new_credential_env(platform: &str) -> String {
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
pub(super) fn write_token(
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

/// Ghi cặp Client ID/Secret OAuth vào hai slot cùng nhóm token. Chuỗi rỗng
/// nghĩa là “không cung cấp” ở create — bỏ qua thay vì xoá slot cũ.
pub(super) fn write_client_slots(
    store: &SecretStore,
    credential_env: &str,
    client_id: &str,
    client_secret: &str,
) -> Result<(), bean_settings::SettingsError> {
    let (Some(id_slot), Some(secret_slot)) = (
        sibling_slot(credential_env, "CLIENT_ID"),
        sibling_slot(credential_env, "CLIENT_SECRET"),
    ) else {
        return Ok(());
    };
    let registry = SecretSlotRegistry::from_names(&[id_slot.as_str(), secret_slot.as_str()]);
    if !client_id.is_empty() {
        store.set(
            &registry,
            &id_slot,
            SecretString::from(client_id.to_string()),
        )?;
    }
    if !client_secret.is_empty() {
        store.set(
            &registry,
            &secret_slot,
            SecretString::from(client_secret.to_string()),
        )?;
    }
    Ok(())
}

/// Ghi hoặc xoá một slot cùng nhóm token; chuỗi rỗng = xoá chủ ý (PATCH).
pub(super) fn set_or_remove_slot(
    store: &SecretStore,
    credential_env: &str,
    suffix: &str,
    value: &str,
) -> Result<(), bean_settings::SettingsError> {
    let Some(slot) = sibling_slot(credential_env, suffix) else {
        return Ok(());
    };
    let registry = SecretSlotRegistry::from_names(&[slot.as_str()]);
    if value.is_empty() {
        if let Err(error) = store.remove(&registry, &slot) {
            tracing::warn!(error = %error, slot = %slot, "Failed to remove social slot from secrets.env");
        }
        return Ok(());
    }
    store.set(&registry, &slot, SecretString::from(value.to_string()))
}

/// Validate Client ID/Secret: không khoảng trắng, ≤ `max` ký tự (rỗng hợp lệ
/// với PATCH = xoá; với create nghĩa là “chưa có”).
pub(super) fn validate_client_field(name: &str, value: &str, max: usize) -> Result<(), ApiFailure> {
    if value.chars().count() > max || value.chars().any(char::is_whitespace) {
        return Err(ApiFailure::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_client",
            format!("`{name}` tối đa {max} ký tự và không chứa khoảng trắng"),
        ));
    }
    Ok(())
}
