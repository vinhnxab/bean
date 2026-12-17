//! Kiểu dữ liệu hồ sơ pháp lý (M42) — tách khỏi [`super::types`] như
//! `types_finance.rs`: mỗi domain có ranh giới đọc riêng, được re-export ngược
//! qua `types` nên đường import `crate::store::LegalX` không đổi.
//!
//! Vòng đời (D39.3): `draft → active` do người thật duyệt qua REST step-up;
//! `active → expired | terminated` chỉ đánh dấu, bản ghi không bao giờ xoá
//! (lưu trữ tối thiểu 10 năm, NĐ 41/2018).

use serde::Serialize;

use super::types::StoreError;

/// Loại hồ sơ pháp lý — enum đóng để báo cáo không lẫn thể loại; hồ sơ đặc
/// biệt khác dùng `Other` kèm `notes` mô tả.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LegalDocKind {
    /// Hợp đồng (thuê, cung cấp, dịch vụ…).
    Contract,
    /// Giấy phép, giấy chứng nhận (ĐKKD, GPKD ngành có điều kiện…).
    License,
    /// Biên bản, quyết định nội bộ (điều lệ, biên bản HĐQT…).
    Minutes,
    /// Khác — mô tả trong `notes`.
    Other,
}

impl LegalDocKind {
    /// Giá trị lưu trong cột `kind` — khớp migration `legal_documents`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Contract => "contract",
            Self::License => "license",
            Self::Minutes => "minutes",
            Self::Other => "other",
        }
    }

    /// Parse giá trị raw từ DB; giá trị lạ là lỗi — dữ liệu lạ phải lộ ra
    /// thay vì bị im lặng quy về `other`.
    ///
    /// # Errors
    /// Thông điệp tiếng Việt khi chuỗi không khớp bất kỳ loại nào.
    pub fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw {
            "contract" => Ok(Self::Contract),
            "license" => Ok(Self::License),
            "minutes" => Ok(Self::Minutes),
            "other" => Ok(Self::Other),
            other => Err(StoreError::Validation(format!(
                "loại hồ sơ pháp lý lạ: `{other}`"
            ))),
        }
    }
}

/// Trạng thái vòng đời hồ sơ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LegalDocStatus {
    /// Nháp — agent/UI vừa tạo, chưa vào sổ hồ sơ chính thức.
    Draft,
    /// Đang hiệu lực — đã được người thật duyệt.
    Active,
    /// Đã hết hạn theo `expiry_date` (hoặc được đánh dấu hết hạn).
    Expired,
    /// Chấm dứt trước hạn (hủy, thanh lý, thay thế).
    Terminated,
}

impl LegalDocStatus {
    /// Giá trị lưu trong cột `status` — khớp migration `legal_documents`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Active => "active",
            Self::Expired => "expired",
            Self::Terminated => "terminated",
        }
    }

    /// Parse giá trị raw từ DB.
    ///
    /// # Errors
    /// Thông điệp tiếng Việt khi chuỗi không khớp bất kỳ trạng thái nào.
    pub fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw {
            "draft" => Ok(Self::Draft),
            "active" => Ok(Self::Active),
            "expired" => Ok(Self::Expired),
            "terminated" => Ok(Self::Terminated),
            other => Err(StoreError::Validation(format!(
                "trạng thái hồ sơ pháp lý lạ: `{other}`"
            ))),
        }
    }
}

/// Bản ghi hồ sơ pháp lý đầy đủ (đọc từ store).
#[derive(Debug, Clone, Serialize)]
pub struct LegalDocument {
    pub id: i64,
    pub kind: LegalDocKind,
    /// Tên văn bản — luôn có, là định danh người đọc.
    pub title: String,
    /// Số văn bản/hợp đồng; rỗng = chưa cấp số.
    pub number: String,
    /// Bên thứ hai (tên hoặc MST); rỗng = hồ sơ nội bộ.
    pub counterparty: String,
    /// `YYYY-MM-DD`; rỗng = chưa ký.
    pub signed_date: String,
    /// `YYYY-MM-DD`; rỗng = hiệu lực từ ngày ký.
    pub effective_date: String,
    /// `YYYY-MM-DD`; rỗng = không xác định hạn (đặc hữu giấy phép vĩnh viễn).
    pub expiry_date: String,
    pub status: LegalDocStatus,
    /// Đường dẫn file đính kèm TRONG workspace (không tuyệt đối) — hồ sơ gốc
    /// để ngoài sổ DB, sổ chỉ trỏ tới; rỗng = bản giấy.
    pub file_path: String,
    pub notes: String,
    pub created_by: String,
    pub approved_by: String,
    /// RFC3339 UTC; rỗng = chưa duyệt.
    pub approved_at: String,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// Dữ liệu tạo hồ sơ mới (luôn là `draft`).
#[derive(Debug, Clone)]
pub struct NewLegalDocument {
    pub kind: LegalDocKind,
    pub title: String,
    pub number: String,
    pub counterparty: String,
    pub signed_date: String,
    pub effective_date: String,
    pub expiry_date: String,
    pub file_path: String,
    pub notes: String,
}
