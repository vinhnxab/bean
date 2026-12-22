use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use super::ws::RiskDto;

/// Metadata session trả về REST.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionDto {
    /// ID session.
    pub id: i64,
    /// Channel sở hữu session.
    pub channel: String,
    /// Chat ID.
    pub chat_id: String,
    /// User ID.
    pub user_id: String,
    /// Tiêu đề.
    pub title: String,
    /// Đã archive hay chưa.
    pub archived: bool,
    /// Thời điểm tạo.
    pub created_at: String,
    /// Thời điểm cập nhật.
    pub updated_at: String,
}

/// Danh sách session.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionListResponse {
    /// Các session.
    pub sessions: Vec<SessionDto>,
}

/// Request tạo session.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CreateSessionRequest {
    /// Tiêu đề tùy chọn.
    pub title: Option<String>,
}

/// Request cập nhật session.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct UpdateSessionRequest {
    /// Tiêu đề mới nếu có.
    pub title: Option<String>,
    /// Trạng thái archive nếu có.
    pub archived: Option<bool>,
}

/// Message REST; `message` là JSON canonical của Message.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MessageDto {
    /// ID message.
    pub id: i64,
    /// Session chứa message.
    pub session_id: i64,
    /// Thứ tự trong session.
    pub seq: u64,
    /// Nội dung canonical JSON.
    pub message: Value,
    /// Thời điểm ghi.
    pub created_at: String,
}

/// Trang message.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MessageListResponse {
    /// Các message.
    pub messages: Vec<MessageDto>,
    /// Các confirm đã giải quyết của phiên (S4) — UI dùng để hiện lại thẻ duyệt
    /// đã chốt trong lịch sử, vì confirm chỉ sống ở WS khi còn pending.
    #[serde(default)]
    pub confirms: Vec<ConfirmLogDto>,
}

/// Một dòng `confirm_log`: hành động đã xin duyệt và kết quả cuối (S4).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ConfirmLogDto {
    /// Session chứa run xin duyệt.
    pub session_id: i64,
    /// Run xin duyệt.
    pub run_id: String,
    /// ID confirm.
    pub confirm_id: String,
    /// Tool bị chặn xác nhận.
    pub tool: String,
    /// Mức rủi ro lúc yêu cầu.
    pub risk: RiskDto,
    /// Nội dung hành động hiển thị (nguyên văn đã xin duyệt).
    pub prompt: String,
    /// `allowed` | `denied` | `expired`.
    pub outcome: String,
    /// Ai quyết định (user id); rỗng khi hệ thống tự hết hạn/huỷ.
    pub decided_by: String,
    /// Role của agent đang chờ duyệt; rỗng khi RBAC tắt.
    pub role: String,
    /// RFC3339 UTC lúc confirm được yêu cầu.
    pub created_at: String,
    /// RFC3339 UTC lúc confirm được giải quyết.
    pub resolved_at: String,
}

/// Mức dùng context của một phiên cho chỉ báo UI (`GET /api/sessions/{id}/context`).
/// Ước lượng `chars/4` + định phí ảnh cố định — cùng công thức với vòng lặp agent.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ContextUsageDto {
    /// Token ước lượng đang dùng (system + lịch sử vừa ngân sách).
    pub used_tokens: u32,
    /// Ngân sách token của phiên (theo role, M21.7).
    pub budget_tokens: u32,
}

/// Query session.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct SessionQuery {
    /// Tìm trong title.
    pub q: Option<String>,
    /// Lọc archive.
    pub archived: Option<bool>,
    /// Giới hạn số kết quả.
    pub limit: Option<usize>,
}

/// Query message.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct MessageQuery {
    /// Chỉ lấy seq trước giá trị này.
    pub before: Option<u64>,
    /// Giới hạn số kết quả.
    pub limit: Option<usize>,
}
/// Query danh sách ghi nhớ.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct MemoryQuery {
    /// Từ khoá tìm kiếm.
    pub q: Option<String>,
    /// Giới hạn kết quả.
    pub limit: Option<usize>,
}

/// Nội dung file bộ nhớ.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemoryFileResponse {
    /// Tên logic MEMORY hoặc USER.
    pub name: String,
    /// Nội dung.
    pub content: String,
}

/// Request cập nhật file bộ nhớ.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct MemoryFileRequest {
    /// Nội dung mới.
    pub content: String,
}

/// Ghi nhớ dài hạn.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemoryDto {
    /// ID ghi nhớ.
    pub id: u64,
    /// Nội dung.
    pub text: String,
    /// Tag.
    pub tags: String,
    /// Thời điểm tạo.
    pub created_at: String,
}

/// Danh sách ghi nhớ.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemoryListResponse {
    /// Các ghi nhớ.
    pub memories: Vec<MemoryDto>,
}

/// Skill tóm tắt.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillSummary {
    /// Tên skill.
    pub name: String,
    /// Mô tả.
    pub description: String,
}

/// Skill đầy đủ.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillDetail {
    /// Tên skill.
    pub name: String,
    /// Mô tả.
    pub description: String,
    /// Nội dung SKILL.md.
    pub content: String,
    /// Đường dẫn thư mục.
    pub directory: String,
}

/// Danh sách skill.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillListResponse {
    /// Các skill.
    pub skills: Vec<SkillSummary>,
}

/// Một dòng audit đã redact.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AuditEntryDto {
    /// Timestamp.
    pub ts: String,
    /// Session ID.
    pub session: i64,
    /// Channel.
    pub channel: String,
    /// Tool hoặc loại sự kiện.
    pub tool: String,
    /// Tham số đã redact.
    pub args: Value,
    /// Kết quả nếu có.
    pub ok: Option<bool>,
    /// Quyết định.
    pub decision: String,
    /// Người quyết định.
    pub decided_by: String,
    /// Lỗi đã lọc.
    pub error: Option<String>,
}

/// Query audit.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct AuditQuery {
    /// Timestamp/offset nội bộ cho phân trang.
    pub before: Option<u64>,
    /// Giới hạn số dòng.
    pub limit: Option<usize>,
}

/// Trang audit.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AuditListResponse {
    /// Các dòng audit.
    pub entries: Vec<AuditEntryDto>,
}

/// Response 501 có kiểu rõ ràng cho phần milestone sau.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NotImplementedResponse {
    /// Mã lỗi.
    pub code: String,
    /// Thông bố.
    pub message: String,
}

/// Response chung cho thao tác xoá.
/// Request tạo/cập nhật tác vụ định kỳ.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct TaskRequest {
    /// Session sẽ chạy task; nếu bỏ trống, server dùng session đang hoạt động của channel/chat.
    #[serde(default)]
    pub session_id: Option<i64>,
    /// Cron theo timezone cấu hình của agent, ví dụ `0 7 * * *`.
    pub cron: String,
    /// Prompt sẽ chạy.
    pub prompt: String,
    /// Channel nhận kết quả.
    pub channel: String,
    /// Chat ID nhận kết quả.
    pub chat_id: String,
    /// Danh sách tool được phép chạy tự động.
    pub allowed_tools: Vec<String>,
    /// Tác vụ có bật hay không.
    pub enabled: Option<bool>,
}

/// Tác vụ định kỳ trả về REST.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TaskDto {
    /// ID tác vụ.
    pub id: u64,
    /// Session sở hữu tác vụ.
    pub session_id: i64,
    /// Cron.
    pub cron: String,
    /// Prompt.
    pub prompt: String,
    /// Channel.
    pub channel: String,
    /// Chat ID.
    pub chat_id: String,
    /// Tool được phép.
    pub allowed_tools: Vec<String>,
    /// Lần chạy kế tiếp UTC.
    pub next_run: String,
    /// Đang bật hay không.
    pub enabled: bool,
    /// Thời điểm tạo UTC.
    pub created_at: String,
    /// Lần chạy gần nhất UTC nếu có.
    pub last_run_at: Option<String>,
    /// Trạng thái lần chạy gần nhất.
    pub last_status: String,
}

/// Danh sách tác vụ định kỳ.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TaskListResponse {
    /// Các tác vụ.
    pub tasks: Vec<TaskDto>,
}

/// Request bật/tắt một tác vụ định kỳ.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct TaskUpdateRequest {
    /// Tác vụ có được bật hay không.
    pub enabled: bool,
}

/// Một skill nháp do learning loop đề xuất.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillDraftDto {
    /// ID nháp ngẫu nhiên.
    pub id: String,
    /// Tên skill.
    pub name: String,
    /// `new` hoặc `update`.
    pub kind: String,
    /// Description của skill được đề xuất.
    pub description: String,
    /// Nội dung đầy đủ với skill mới, unified diff với skill sửa.
    pub content: String,
    /// Lý do reflection đưa ra.
    pub reason: String,
    /// Trạng thái duyệt.
    pub status: String,
    /// Timestamp tạo RFC3339 UTC.
    pub created_at: String,
}

/// Danh sách skill nháp.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillDraftListResponse {
    /// Các nháp.
    pub drafts: Vec<SkillDraftDto>,
}

/// Empty JSON body for draft approve/reject; the draft id is in the path.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SkillDraftDecisionRequest {}

/// Kết quả duyệt/từ chối skill nháp.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SkillDraftDecisionResponse {
    /// ID nháp.
    pub id: String,
    /// Trạng thái sau quyết định.
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DeleteResponse {
    /// Đã xoá hay không.
    pub deleted: bool,
}

/// Response thành công tối giểu.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OkResponse {
    /// Thao tác thành công.
    pub ok: bool,
}
