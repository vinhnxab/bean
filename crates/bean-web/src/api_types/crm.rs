use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Một liên hệ trong danh bạ CRM (`GET /api/crm/contacts`).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct CrmContactDto {
    pub id: i64,
    /// Tên liên hệ — luôn có.
    pub name: String,
    /// Công ty/tổ chức; rỗng = liên hệ cá nhân.
    pub company: String,
    /// Email; rỗng = chưa có.
    pub email: String,
    /// Số điện thoại; rỗng = chưa có.
    pub phone: String,
    /// `active` | `archived`.
    pub status: String,
    pub notes: String,
    pub created_by: String,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// Tham số `GET /api/crm/contacts`.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct CrmContactsQuery {
    /// Từ khóa tra (khớp tên/công ty/email) — bắt buộc khác rỗng (D40:
    /// không có cách liệt kê toàn bộ danh bạ).
    #[serde(default)]
    #[ts(optional)]
    pub q: Option<String>,
    /// Đọc cả liên hệ đã lưu trữ (mặc định ẩn).
    #[serde(default)]
    #[ts(optional)]
    pub include_archived: Option<bool>,
    /// Số liên hệ tối đa (1..=100, mặc định 20).
    #[serde(default)]
    #[ts(optional)]
    pub limit: Option<u32>,
}

/// `GET /api/crm/contacts?q=` — kết quả tra danh bạ.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct CrmContactsListResponse {
    pub contacts: Vec<CrmContactDto>,
}

/// Một lượt tiếp xúc với liên hệ.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct CrmTouchDto {
    pub id: i64,
    pub contact_id: i64,
    /// Tóm tắt lượt tiếp xúc.
    pub summary: String,
    /// Việc cần làm tiếp theo; rỗng = không có.
    pub next_action: String,
    /// `YYYY-MM-DD`; rỗng = không hẹn ngày.
    pub next_action_date: String,
    pub created_by: String,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// `GET /api/crm/contacts/{id}/touches` — liên hệ + lịch sử tiếp xúc.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct CrmTouchesResponse {
    pub contact: CrmContactDto,
    /// Mới nhất trước.
    pub touches: Vec<CrmTouchDto>,
}

/// Một cặp (liên hệ, lượt tiếp xúc) follow-up đến hạn.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct CrmFollowupDto {
    pub contact: CrmContactDto,
    pub touch: CrmTouchDto,
}

/// Tham số `GET /api/crm/followups`.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct CrmFollowupsQuery {
    /// Cửa sổ ngày tới (0..=90, mặc định 7); follow-up đã trễ luôn có mặt.
    #[serde(default)]
    #[ts(optional)]
    pub days: Option<u32>,
}

/// `GET /api/crm/followups?days=` — việc tiếp theo đến hạn, sớm nhất trước.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct CrmFollowupsResponse {
    pub followups: Vec<CrmFollowupDto>,
}

/// Request `POST /api/crm/contacts/{id}/archive`.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CrmArchiveRequest {
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// Response `POST /api/crm/contacts/{id}/archive`.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct CrmArchiveResponse {
    /// `false` khi id không tồn tại hoặc đã archived (idempotent).
    pub updated: bool,
}
