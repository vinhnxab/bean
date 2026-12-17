//! Kiểu dữ liệu CRM (M43) — tách khỏi [`super::types`] như `types_legal.rs`:
//! mỗi domain có ranh giới đọc riêng, được re-export ngược qua `types` nên
//! đường import `crate::store::CrmX` không đổi.
//!
//! Vòng đời: liên hệ sinh ra là `active`; `active → archived` chỉ ĐÁNH DẤU
//! qua `archive_crm_contact` — sổ CRM không có đường xoá, lịch sử tiếp xúc
//! (`crm_touches`) gắn với liên hệ sống nguyên vẹn.

use serde::Serialize;

use super::types::StoreError;

/// Trạng thái vòng đời liên hệ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CrmStatus {
    /// Đang chăm sóc — xuất hiện trong danh sách mặc định và `crm_followups_due`.
    Active,
    /// Đã lưu trữ — ẩn khỏi danh sách mặc định, vẫn đọc được khi hỏi tường minh.
    Archived,
}

impl CrmStatus {
    /// Giá trị lưu trong cột `status` — khớp migration `crm_contacts`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
        }
    }

    /// Parse giá trị raw từ DB; giá trị lạ là lỗi — dữ liệu lạ phải lộ ra
    /// thay vì bị im lặng quy về `active`.
    ///
    /// # Errors
    /// Thông điệp tiếng Việt khi chuỗi không khớp bất kỳ trạng thái nào.
    pub fn parse(raw: &str) -> Result<Self, StoreError> {
        match raw {
            "active" => Ok(Self::Active),
            "archived" => Ok(Self::Archived),
            other => Err(StoreError::Validation(format!(
                "trạng thái liên hệ CRM lạ: `{other}`"
            ))),
        }
    }
}

/// Bản ghi liên hệ đầy đủ (đọc từ store).
#[derive(Debug, Clone, Serialize)]
pub struct CrmContact {
    pub id: i64,
    /// Tên liên hệ — luôn có, là định danh người đọc.
    pub name: String,
    /// Công ty/tổ chức; rỗng = liên hệ cá nhân.
    pub company: String,
    /// Email; rỗng = chưa có.
    pub email: String,
    /// Số điện thoại; rỗng = chưa có.
    pub phone: String,
    pub status: CrmStatus,
    pub notes: String,
    pub created_by: String,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// Dữ liệu tạo liên hệ mới (luôn là `active`).
#[derive(Debug, Clone)]
pub struct NewCrmContact {
    pub name: String,
    pub company: String,
    pub email: String,
    pub phone: String,
    pub notes: String,
}

/// Một lượt tiếp xúc với liên hệ (cuộc gọi, buổi họp, email…).
#[derive(Debug, Clone, Serialize)]
pub struct CrmTouch {
    pub id: i64,
    pub contact_id: i64,
    /// Tóm tắt lượt tiếp xúc — luôn có.
    pub summary: String,
    /// Việc cần làm tiếp theo; rỗng = không có.
    pub next_action: String,
    /// `YYYY-MM-DD`; rỗng = không có mốc thời gian (không vào `crm_followups_due`).
    pub next_action_date: String,
    pub created_by: String,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// Dữ liệu ghi một lượt tiếp xúc mới.
#[derive(Debug, Clone)]
pub struct NewCrmTouch {
    pub contact_id: i64,
    pub summary: String,
    pub next_action: String,
    pub next_action_date: String,
}
