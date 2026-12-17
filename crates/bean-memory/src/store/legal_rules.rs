//! Luật nghiệp vụ hồ sơ pháp lý dùng chung **cả hai** bản cài đặt `Store` (M42)
//! — cùng mẫu với `finance_rules.rs`: mọi bất biến kiểm ở **một** chỗ, bản
//! in-memory và PostgreSQL đều đi qua đây nên contract test có ý nghĩa (K7).
//!
//! Tính hạn kê khai (nghĩa vụ định kỳ) KHÔNG nằm ở đây — đó là nghiệp vụ đọc
//! thuần của tool `legal_deadlines` (crate `bean-legal`), không đụng store.

use super::types::StoreError;

/// Trần ký tự metadata — chặn rác, không phải giới hạn nghiệp vụ.
pub(super) const TITLE_MAX: usize = 300;
pub(super) const NUMBER_MAX: usize = 100;
pub(super) const COUNTERPARTY_MAX: usize = 300;
pub(super) const FILE_PATH_MAX: usize = 500;
pub(super) const NOTES_MAX: usize = 1000;

/// Kiểm định dạng `YYYY-MM-DD`; trả ngày đã trim. Chuỗi rỗng là HỢP LỆ —
/// nhiều hồ sơ chưa ký/chưa cấp số (khác finance: ngày chứng từ bắt buộc).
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

/// Hai ngày đều có giá trị thì hiệu lực không được MUỘN hơn hết hạn.
///
/// # Errors
/// Thông điệp tiếng Việt khi khoảng ngày đảo ngược.
pub(super) fn validate_date_order(
    effective_date: &str,
    expiry_date: &str,
) -> Result<(), StoreError> {
    if effective_date.is_empty() || expiry_date.is_empty() {
        return Ok(());
    }
    let effective = chrono::NaiveDate::parse_from_str(effective_date, "%Y-%m-%d");
    let expiry = chrono::NaiveDate::parse_from_str(expiry_date, "%Y-%m-%d");
    if let (Ok(effective), Ok(expiry)) = (effective, expiry)
        && expiry < effective
    {
        return Err(StoreError::Validation(
            "ngày hết hạn không được trước ngày hiệu lực".into(),
        ));
    }
    Ok(())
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

/// Đường dẫn file đính kèm phải NỘI TẠI workspace: cấm tuyệt đối, cấm `..`,
/// cấm ký tự thoát — file gốc để ngoài sổ DB nhưng sổ không được thành cột
/// mốc đọc lòng vòng ra máy.
///
/// # Errors
/// Thông điệp tiếng Việt khi đường dẫn trỏ ra ngoài workspace.
pub(super) fn validate_file_path(raw: &str) -> Result<String, StoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.chars().count() > FILE_PATH_MAX {
        return Err(StoreError::Validation(
            "đường dẫn file đính kèm quá dài (tối đa 500 ký tự)".into(),
        ));
    }
    let normalized = trimmed.replace('\\', "/");
    if normalized.starts_with('/')
        || normalized.contains("..")
        || normalized.contains('\n')
        || normalized.contains('\0')
    {
        return Err(StoreError::Validation(
            "đường dẫn file đính kèm phải là đường dẫn tương đối trong workspace, không chứa `..`"
                .into(),
        ));
    }
    Ok(normalized)
}
