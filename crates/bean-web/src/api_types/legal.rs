use serde::{Deserialize, Serialize};
use ts_rs::TS;

// ---------------------------------------------------------------------------
// M42 — Sổ hồ sơ pháp lý (D39): REST mirror các kiểu của `bean-memory`.
// Hồ sơ sinh ra luôn `draft`; duyệt `draft → active` chỉ qua REST admin +
// step-up (D39.3); hết hiệu lực chỉ ĐÁNH DẤU, không xoá (D39.4).
// ---------------------------------------------------------------------------

/// Một hồ sơ pháp lý trong sổ (hợp đồng/giấy phép/biên bản).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LegalDocumentDto {
    pub id: i64,
    /// `contract` | `license` | `minutes` | `other`.
    pub kind: String,
    pub title: String,
    /// Số văn bản; rỗng = chưa cấp số.
    pub number: String,
    /// Bên thứ hai; rỗng = không ghi.
    pub counterparty: String,
    /// `YYYY-MM-DD`; rỗng = chưa ký.
    pub signed_date: String,
    /// `YYYY-MM-DD`; rỗng = chưa có hiệu lực.
    pub effective_date: String,
    /// `YYYY-MM-DD`; rỗng = không thời hạn.
    pub expiry_date: String,
    /// `draft` | `active` | `expired` | `terminated`.
    pub status: String,
    /// Đường dẫn file nội workspace; rỗng = chưa đính kèm.
    pub file_path: String,
    pub notes: String,
    /// `agent:s<id>` | `ui:<user>`.
    pub created_by: String,
    /// Rỗng khi còn nháp.
    pub approved_by: String,
    /// RFC3339 UTC; rỗng khi còn nháp.
    pub approved_at: String,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// Tham số `GET /api/legal/documents`.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct LegalDocumentsQuery {
    /// Lọc loại: `contract` | `license` | `minutes` | `other`; bỏ trống = tất cả.
    #[serde(default)]
    #[ts(optional)]
    pub kind: Option<String>,
    /// Lọc trạng thái: `draft` | `active` | `expired` | `terminated`; bỏ trống = tất cả.
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    /// Số hồ sơ tối đa (1..=500, mặc định 100).
    #[serde(default)]
    #[ts(optional)]
    pub limit: Option<u32>,
}

/// `GET /api/legal/documents` — sổ hồ sơ pháp lý, id tăng dần.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LegalDocumentsListResponse {
    pub documents: Vec<LegalDocumentDto>,
}

/// `POST /api/legal/documents` — tạo hồ sơ NHÁP (tag `legal-draft`, chưa có
/// hiệu lực). Duyệt qua `approve` là hành động admin + step-up (D39.3).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LegalDocumentCreateRequest {
    /// `contract` | `license` | `minutes` | `other`.
    pub kind: String,
    /// Tên văn bản, 1..=300 ký tự.
    pub title: String,
    #[serde(default)]
    pub number: String,
    #[serde(default)]
    pub counterparty: String,
    /// `YYYY-MM-DD`; rỗng = chưa ký.
    #[serde(default)]
    pub signed_date: String,
    /// `YYYY-MM-DD`; rỗng = chưa có hiệu lực.
    #[serde(default)]
    pub effective_date: String,
    /// `YYYY-MM-DD`; rỗng = không thời hạn (không được trước ngày hiệu lực).
    #[serde(default)]
    pub expiry_date: String,
    /// Đường dẫn file nội workspace (tương đối); rỗng = chưa đính kèm.
    #[serde(default)]
    pub file_path: String,
    /// Ghi chú, tối đa 1000 ký tự.
    #[serde(default)]
    pub notes: String,
}

/// `POST /api/legal/documents/{id}/approve` — duyệt hồ sơ: `draft → active`,
/// admin + step-up (D39.3), ghi audit.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LegalDocumentApproveRequest {
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// Kết quả duyệt hồ sơ pháp lý.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LegalDocumentApproveResponse {
    /// `false` khi id không tồn tại hoặc không còn là draft (idempotent).
    pub updated: bool,
}

/// `PATCH /api/legal/documents/{id}` — đánh dấu kết vòng đời: chỉ hồ sơ đang
/// hiệu lực mới nhận `expired`/`terminated`; không có đường xoá (D39.4).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LegalDocumentStatusRequest {
    /// Chỉ nhận `expired` | `terminated`.
    pub status: String,
}

/// Kết quả đánh dấu trạng thái hồ sơ.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct LegalDocumentStatusResponse {
    /// `false` khi id không tồn tại.
    pub updated: bool,
}

/// Một nghĩa vụ pháp lý đã tính hạn (`GET /api/legal/deadlines`).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LegalDeadlineDto {
    /// Tên nghĩa vụ, ví dụ "Kê khai và nộp thuế GTGT theo tháng".
    pub obligation: String,
    /// Kỳ áp dụng, ví dụ `2026-12` / `quý 4 năm 2026` / `năm tài chính 2025`.
    pub period: String,
    /// Hạn cuối `YYYY-MM-DD`.
    pub due_date: String,
    /// Số ngày còn lại tính từ `as_of`.
    pub days_left: i64,
    /// Căn cứ pháp lý, ví dụ "Đ.44 Luật Quản lý thuế 38/2019/QH14".
    pub legal_basis: String,
}

/// Tham số `GET /api/legal/deadlines`.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct LegalDeadlinesQuery {
    /// Ngày mốc `YYYY-MM-DD`; bỏ trống = hôm nay.
    #[serde(default)]
    #[ts(optional)]
    pub as_of: Option<String>,
}

/// `GET /api/legal/deadlines?as_of=` — hạn kê khai/nộp thuế sắp tới, tăng dần
/// theo hạn. Chỉ chứa hạn chưa trôi qua; kết luận tham khảo, không thay cơ
/// quan thuế.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LegalDeadlinesResponse {
    /// Ngày mốc đã dùng để tính.
    pub as_of: String,
    pub deadlines: Vec<LegalDeadlineDto>,
}

/// Một hóa đơn có vấn đề hình thức (`GET /api/legal/check/invoices`).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LegalInvoiceIssueDto {
    /// ID hóa đơn trong sổ kế toán.
    pub invoice_id: i64,
    /// Danh sách vấn đề hình thức (MST, ngày, mức thuế, tổng tiền, trường bắt buộc).
    pub problems: Vec<String>,
}

/// Tham số `GET /api/legal/check/invoices`.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct LegalCheckInvoicesQuery {
    /// Số hóa đơn gần nhất cần kiểm (1..=200, mặc định 50).
    #[serde(default)]
    #[ts(optional)]
    pub limit: Option<u32>,
}

/// `GET /api/legal/check/invoices?limit=` — đối chiếu hình thức hóa đơn sổ
/// kế toán với NĐ 123/2020 + TT 78/2021. Kết luận tham khảo — không thay được
/// cơ quan thuế.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LegalCheckInvoicesResponse {
    /// Số hóa đơn đã kiểm.
    pub checked: usize,
    /// Số hóa đơn đạt (không có vấn đề).
    pub ok_count: usize,
    pub issues: Vec<LegalInvoiceIssueDto>,
}

// ───────────────────────── CRM (M43, D40) ─────────────────────────
