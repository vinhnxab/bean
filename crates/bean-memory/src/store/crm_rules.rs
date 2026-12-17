//! Luật nghiệp vụ CRM dùng chung **cả hai** bản cài đặt `Store` (M43) — cùng
//! mẫu với `legal_rules.rs`: mọi bất biến kiểm ở **một** chỗ, bản in-memory và
//! PostgreSQL đều đi qua đây nên contract test có ý nghĩa (K7).
//!
//! Email chỉ kiểm có đúng một `@` (kiểm đơn giản, không phải chuẩn RFC) —
//! sổ CRM là sổ chăm sóc, không phải cổng gửi thư.

use super::types::StoreError;

/// Trần ký tự metadata — chặn rác, không phải giới hạn nghiệp vụ.
pub(super) const NAME_MAX: usize = 200;
pub(super) const COMPANY_MAX: usize = 200;
pub(super) const EMAIL_MAX: usize = 200;
pub(super) const PHONE_MAX: usize = 200;
pub(super) const NOTES_MAX: usize = 2000;
pub(super) const SUMMARY_MAX: usize = 2000;
pub(super) const NEXT_ACTION_MAX: usize = 500;

/// Kiểm định dạng `YYYY-MM-DD`; trả ngày đã trim. Chuỗi rỗng là HỢP LỆ —
/// không phải mọi lượt tiếp xúc đều có mốc việc tiếp theo.
///
/// # Errors
/// Thông điệp tiếng Việt khi ngày không parse được.
pub(super) fn validate_optional_date(raw: &str, field: &str) -> Result<String, StoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map(|_| trimmed.to_string())
        .map_err(|_| {
            StoreError::Validation(format!(
                "{field} không hợp lệ: `{raw}` (cần định dạng YYYY-MM-DD)"
            ))
        })
}

/// Kiểm chuỗi metadata không rỗng/quá trần — trả chuỗi đã trim.
///
/// # Errors
/// Thông điệp tiếng Việt khi rỗng hoặc vượt trần ký tự (đếm theo `char`,
/// không đếm byte — UTF-8 an toàn).
pub(super) fn validate_text(
    raw: &str,
    field: &str,
    max: usize,
    required: bool,
) -> Result<String, StoreError> {
    let trimmed = raw.trim();
    if required && trimmed.is_empty() {
        return Err(StoreError::Validation(format!("{field} không được rỗng")));
    }
    if trimmed.chars().count() > max {
        return Err(StoreError::Validation(format!(
            "{field} quá dài (tối đa {max} ký tự)"
        )));
    }
    Ok(trimmed.to_string())
}

/// Kiểm email ở mức tối giản: không rỗng thì phải chứa đúng một `@`.
///
/// # Errors
/// Thông điệp tiếng Việt khi email không có hoặc có nhiều hơn một `@`.
pub(super) fn validate_email(raw: &str) -> Result<String, StoreError> {
    let trimmed = validate_text(raw, "email", EMAIL_MAX, false)?;
    if trimmed.is_empty() {
        return Ok(trimmed);
    }
    if trimmed.matches('@').count() != 1 {
        return Err(StoreError::Validation(format!(
            "email không hợp lệ: `{trimmed}` (phải chứa đúng một `@`)"
        )));
    }
    Ok(trimmed)
}
