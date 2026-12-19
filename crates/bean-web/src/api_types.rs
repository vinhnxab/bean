//! Kiểu dữ liệu public của REST/WebSocket.
//!
//! Đây là nguồn duy nhất cho binding TypeScript; không định nghĩa song song trong web UI.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// Tên cookie phiên đăng nhập.
pub const SESSION_COOKIE: &str = "bean_session";

/// Request đăng nhập.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LoginRequest {
    /// Mật khẩu người dùng.
    pub password: String,
}

/// Response đăng nhập tối thiểu, không chứa token.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LoginResponse {
    /// User ID hiện tại.
    pub user_id: String,
}

/// Response kiểm tra phiên.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AuthMeResponse {
    /// User ID hiện tại.
    pub user_id: String,
}

/// Response logout.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LogoutResponse {
    /// Luôn true sau khi xoá session.
    pub ok: bool,
}

/// Request đổi mật khẩu.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ChangePasswordRequest {
    /// Token phiên hiện tại của người gọi (lấy từ cookie), dùng để cấp session mới.
    #[serde(default)]
    #[ts(optional)]
    pub token: Option<String>,
    /// Mật khẩu hiện tại.
    pub current_password: String,
    /// Mật khẩu mới (tối thiểu 12 ký tự).
    pub new_password: String,
}

/// Response đổi mật khẩu.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ChangePasswordResponse {
    /// Luôn true khi thành công.
    pub ok: bool,
}

/// Response trạng thái runtime.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StatusResponse {
    /// Phiên bản binary.
    pub version: String,
    /// Model đang dùng.
    pub model: String,
    /// Trần số bước của một lượt chat.
    pub max_steps: u32,
    /// Ngân sách token/ngày.
    pub daily_token_budget: u64,
    /// Token đã dùng hôm nay.
    pub tokens_used: u64,
    /// Uptime tính bằng giây.
    pub uptime_seconds: u64,
    /// Các channel đang chạy.
    pub channels: Vec<String>,
    /// Role của người gọi khi RBAC bật (M21); `None` khi RBAC tắt — khi đó chỉ có
    /// ngân sách toàn instance, không có sổ riêng role nào để hiện.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub role: Option<String>,
    /// Ngân sách token/ngày **hiệu lực cho role này** (`[[roles]].daily_token_budget`,
    /// rơi về ngân sách toàn instance khi role không khai báo riêng) — đúng trần mà
    /// `ensure_role_daily_budget` chặn trong agent loop (M21.7). `None` khi RBAC tắt.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub role_daily_token_budget: Option<u64>,
    /// Token role này đã dùng hôm nay (sổ riêng `usage_by_role`). `None` khi RBAC tắt.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub role_tokens_used: Option<u64>,
    /// Trạng thái chờ restart (M31): khoá cấu hình `apply = restart` đã ghi đĩa
    /// chưa hiệu lực và/hoặc bản mới đã cài qua `bean update`. UI dùng để hiện
    /// banner "Khởi động lại ngay / Để sau".
    pub restart: RestartStatusDto,
}

/// Trạng thái "cần khởi động lại" (M31) trong `GET /api/status`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RestartStatusDto {
    /// `true` khi có ít nhất một lý do chờ restart.
    pub required: bool,
    /// Lý do ở dạng đã định dạng sẵn để hiển thị (khoá chưa hiệu lực, bản mới
    /// đã cài). Rỗng khi `required = false`.
    pub reasons: Vec<String>,
}

/// Response của `POST /api/system/restart` (M31).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RestartResponse {
    /// Luôn true — yêu cầu đã nhận, tiến trình sẽ tắt êm rồi chạy lại binary.
    pub restarting: bool,
}

/// Cấu hình LLM runtime, đã khử secret (mục 15.6).
///
/// Chỉ có *tên* biến môi trường của API key; giá trị không bao giờ đi qua endpoint
/// này. `key_configured` đủ để UI nói "key đã cấu hình / thiếu" mà không lộ gì.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LlmConfigResponse {
    /// Provider đang dùng (`anthropic` | `openai_compat`).
    pub provider: String,
    /// Model đang dùng.
    pub model: String,
    /// Danh sách model được phép chuyển runtime (nguồn của `/model`).
    pub allowed_models: Vec<String>,
    /// Tên biến môi trường chứa API key.
    pub api_key_env: String,
    /// Base URL ghi đè (openai_compat / Ollama); `null` khi dùng mặc định.
    pub base_url: Option<String>,
    /// Trần token output của một lượt gọi.
    pub max_tokens: u32,
    /// Biến môi trường `api_key_env` có giá trị trong process hay không.
    pub key_configured: bool,
    /// Các profile có thể hot-swap (kèm profile `"default"` đứng đầu).
    pub providers: Vec<LlmProviderInfo>,
}

/// Một profile provider trong danh sách switch, đã khử secret.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LlmProviderInfo {
    /// Tên profile (`"default"` = cấu hình `[llm]` gốc lúc khởi động).
    pub name: String,
    /// Provider LLM (`anthropic` | `openai_compat`).
    pub provider: String,
    /// Model mặc định của profile.
    pub model: String,
    /// Model được phép chọn trong profile.
    pub allowed_models: Vec<String>,
    /// Base URL ghi đè; `null` khi dùng mặc định.
    pub base_url: Option<String>,
    /// Trần token cho mỗi lượt gọi của profile.
    pub max_tokens: u32,
    /// Tên biến môi trường chứa API key; rỗng = provider không cần key.
    pub api_key_env: String,
    /// Biến môi trường (nếu cần) có giá trị trong process hay không.
    pub key_configured: bool,
    /// 4 ký tự cuối của key đã lưu trực tiếp trong `bean.toml` (vd `"••••ed6"`);
    /// `null` = profile không có key trong file (resolve từ env). Giá trị key
    /// nguyên vẹn không bao giờ được trả về client.
    #[serde(default)]
    pub api_key_hint: Option<String>,
    /// Profile đang có hiệu lực.
    pub active: bool,
}

/// Request hot-swap provider; `model` tuỳ chọn (mặc định = model của profile).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LlmProviderSwitchRequest {
    /// Tên profile muốn chuyển sang.
    pub profile: String,
    /// Model muốn dùng; `null` = model mặc định của profile.
    #[serde(default)]
    pub model: Option<String>,
}

/// Request tạo profile provider mới.
///
/// Ranh giới secret: `api_key` là trường **ghi một chiều** — client gửi key mới qua
/// body đúng một lúc lưu xuống `bean.toml` (file tự chmod 0600); mọi GET trả về
/// chỉ có `api_key_hint` (4 ký tự cuối), không bao giờ key nguyên vẹn.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LlmProviderCreateRequest {
    /// Tên profile mới; kebab-case, không được là `"default"` hay trùng tên sẵn có.
    pub name: String,
    /// Provider LLM (`anthropic` | `openai_compat`).
    pub provider: String,
    /// Model mặc định của profile.
    pub model: String,
    /// Model được phép chọn trong profile; rỗng = chỉ model mặc định.
    #[serde(default)]
    pub allowed_models: Vec<String>,
    /// Tên biến môi trường chứa API key; rỗng = provider không cần key.
    #[serde(default)]
    pub api_key_env: String,
    /// API key dán trực tiếp để lưu trong `bean.toml`; `null` = resolve từ env.
    #[serde(default)]
    pub api_key: Option<String>,
    /// Base URL ghi đè; `null` = dùng mặc định của provider.
    #[serde(default)]
    pub base_url: Option<String>,
    /// Trần token output; `null` = mặc định 4096.
    #[serde(default)]
    pub max_tokens: Option<u32>,
}

/// Request sửa profile provider. Tên không đổi được — nó là định danh trong URL.
///
/// `api_key` có ba semantics: `null` = giữ key hiện tại (Keep), `""` = xoá key
/// đã lưu (Clear), chuỗi khác = ghi đè (Set). Đặc tả trong [`bean_core::ApiKeyUpdate`].
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LlmProviderUpdateRequest {
    /// Provider LLM (`anthropic` | `openai_compat`).
    pub provider: String,
    /// Model mặc định của profile.
    pub model: String,
    /// Model được phép chọn trong profile; rỗng = chỉ model mặc định.
    #[serde(default)]
    pub allowed_models: Vec<String>,
    /// Tên biến môi trường chứa API key; rỗng = provider không cần key.
    #[serde(default)]
    pub api_key_env: String,
    /// `null` = giữ key hiện tại; `""` = xoá; chuỗi khác = ghi đè key trong file.
    #[serde(default)]
    pub api_key: Option<String>,
    /// Base URL ghi đè; `null` = dùng mặc định của provider.
    #[serde(default)]
    pub base_url: Option<String>,
    /// Trần token output; `null` = mặc định 4096.
    #[serde(default)]
    pub max_tokens: Option<u32>,
}

/// Request đổi model runtime; model phải nằm trong `allowed_models`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LlmModelUpdateRequest {
    /// Model muốn chuyển sang.
    pub model: String,
}

/// Response sau khi đổi model runtime.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LlmModelUpdateResponse {
    /// Model đang có hiệu lực cho run kế tiếp.
    pub model: String,
}

/// Lỗi API ổn định.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ApiError {
    /// Mã ổn định cho client.
    pub code: String,
    /// Thông bố an toàn cho client.
    pub message: String,
}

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

// ---------------------------------------------------------------------------
// Bean World — bảng công việc Project → Task → Note dùng chung người thật + agent
// ---------------------------------------------------------------------------

/// Project Bean World trả về REST.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkProjectDto {
    /// ID project.
    pub id: u64,
    /// Tên project, duy nhất.
    pub name: String,
    /// Mô tả mục đích.
    pub description: String,
    /// `active` hoặc `archived`.
    pub status: String,
    /// Thời điểm tạo UTC.
    pub created_at: String,
    /// Thời điểm cập nhật cuối UTC.
    pub updated_at: String,
}

/// Danh sách project Bean World.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkProjectListResponse {
    /// Các project, mới nhất trước.
    pub projects: Vec<WorkProjectDto>,
}

/// Request tạo project Bean World.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct WorkProjectCreateRequest {
    /// Tên project, 1..=120 ký tự, duy nhất.
    pub name: String,
    /// Mô tả mục đích; tối đa 4000 ký tự.
    #[serde(default)]
    pub description: String,
}

/// Request đổi trạng thái project (`active`/`archived`).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct WorkProjectStatusRequest {
    /// Trạng thái mới: `active` hoặc `archived`.
    pub status: String,
}

/// Task Bean World trả về REST.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkTaskDto {
    /// ID task.
    pub id: u64,
    /// ID project chứa task.
    pub project_id: u64,
    /// Tiêu đề việc.
    pub title: String,
    /// Thông tin liên quan.
    pub notes: String,
    /// `open`/`in_progress`/`blocked`/`done`.
    pub status: String,
    /// `low`/`normal`/`high`.
    pub priority: String,
    /// Role subagent được giao; rỗng = chưa giao.
    pub assignee: String,
    /// Ai tạo: `user:<id>` hoặc `agent`.
    pub created_by: String,
    /// Thời điểm tạo UTC.
    pub created_at: String,
    /// Thời điểm cập nhật cuối UTC.
    pub updated_at: String,
    /// Thời điểm xong (chỉ khi `status = done`).
    pub done_at: Option<String>,
}

/// Danh sách task Bean World.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkTaskListResponse {
    /// Các task, mới nhất trước.
    pub tasks: Vec<WorkTaskDto>,
}

/// Request tạo task Bean World.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct WorkTaskCreateRequest {
    /// Project chứa task.
    pub project_id: u64,
    /// Tiêu đề việc, 1..=200 ký tự.
    pub title: String,
    /// Thông tin liên quan ban đầu; tối đa 4000 ký tự.
    #[serde(default)]
    pub notes: String,
    /// Role subagent được giao; rỗng = chưa giao.
    #[serde(default)]
    pub assignee: String,
    /// `low`/`normal`/`high`; mặc định `normal`.
    #[serde(default = "default_work_priority")]
    pub priority: String,
}

/// Request cập nhật một phần task Bean World; bỏ qua trường không đổi.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct WorkTaskUpdateRequest {
    /// Sửa tiêu đề.
    #[serde(default)]
    pub title: Option<String>,
    /// Ghi đè thông tin liên quan.
    #[serde(default)]
    pub notes: Option<String>,
    /// Đổi trạng thái.
    #[serde(default)]
    pub status: Option<String>,
    /// Đổi priority.
    #[serde(default)]
    pub priority: Option<String>,
    /// Giao việc cho role; chuỗi rỗng = huỷ giao.
    #[serde(default)]
    pub assignee: Option<String>,
}

/// Ghi chú trao đổi trên task Bean World.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkNoteDto {
    /// ID ghi chú.
    pub id: u64,
    /// ID task chứa ghi chú.
    pub task_id: u64,
    /// Ai viết: `user:<id>` hoặc `agent`.
    pub author: String,
    /// Nội dung.
    pub text: String,
    /// Thời điểm viết UTC.
    pub created_at: String,
}

/// Danh sách ghi chú của một task (cũ nhất trước).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkNoteListResponse {
    /// Các ghi chú.
    pub notes: Vec<WorkNoteDto>,
}

/// Request thêm ghi chú vào task Bean World.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct WorkNoteCreateRequest {
    /// Nội dung ghi chú, 1..=4000 ký tự.
    pub text: String,
}

/// Mặc định priority khi request không gửi trường này.
fn default_work_priority() -> String {
    "normal".to_string()
}

// ---------------------------------------------------------------------------
// Workspace editor — đọc/ghi file workspace cho UI (đi qua path jail)
// ---------------------------------------------------------------------------

/// Danh sách file workspace cho file tree của editor.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkspaceFileListResponse {
    /// Đường dẫn tương đối của file (dấu `/`, đã sort). Bỏ cây `.git/`.
    pub files: Vec<String>,
    /// `true` khi danh sách bị cắt ở trần server — tree không đầy đủ.
    pub truncated: bool,
}

/// Query đọc một file workspace.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct WorkspaceFileQuery {
    /// Đường dẫn tương đối trong workspace (ví dụ `src/main.rs`).
    pub path: String,
}

/// Nội dung một file workspace.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkspaceFileResponse {
    /// Đường dẫn tương đối đã chuẩn hoá.
    pub path: String,
    /// Nội dung văn bản (UTF-8); file nhị phân bị từ chối ở tầng handler.
    pub content: String,
    /// `true` khi file dài hơn trần đọc — `content` chỉ là phần đầu.
    pub truncated: bool,
    /// Kích thước file trên đĩa (byte) — để UI nói "đang xem N KB".
    pub size: u64,
}

/// Request ghi file workspace từ editor.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct WorkspaceFileWriteRequest {
    /// Đường dẫn tương đối trong workspace.
    pub path: String,
    /// Nội dung văn bản mới (ghi đè toàn file).
    pub content: String,
}

/// Response sau khi ghi file workspace.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkspaceFileWriteResponse {
    /// Đường dẫn đã ghi.
    pub path: String,
    /// Số byte đã ghi đĩa.
    pub size: u64,
}

/// Mức rủi ro wire.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RiskDto {
    Safe,
    Confirm,
    Dangerous,
}

/// Quyết định xác nhận.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DecisionDto {
    Allow,
    AllowInSession,
    /// (D32) "Luôn cho phép (project)" — lưu `project_tool_allows`, bền vững qua restart.
    AllowInProject,
    Deny,
}

/// Trạng thái sống của agent, ánh xạ từ `bean_types::AgentStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AgentStatusDto {
    /// Rảnh.
    Idle,
    /// Đang chạy.
    Working,
    /// Đang chờ người dùng duyệt.
    AwaitingYou,
}

/// Quan hệ kiến trúc với Manager, ánh xạ từ `bean_types::AgentRelation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AgentRelationDto {
    /// Manager điều phối.
    Manages,
    /// Review kiểu four-eyes, không tự duyệt.
    Reviews,
    /// Hàm kiểm soát độc lập: quan sát/kiểm chứng, nhận việc bằng đường thường (D43.6).
    Observes,
    /// Cảnh báo thẳng tới người quản trị, không qua Manager.
    AlertsDirectly,
}

/// Báo cáo chuẩn hoá `{status, summary, risks}` của một agent.
///
/// Đây là **báo cáo đã chuẩn hoá**, không phải dữ liệu thô: UI không có
/// đường nào để đọc log hay output tool của agent con.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AgentReportDto {
    /// Tên role.
    pub role: String,
    /// Trạng thái sống.
    pub status: AgentStatusDto,
    /// Một dòng tóm tắt.
    pub summary: String,
    /// Rủi ro đang mở.
    pub risks: Vec<String>,
    /// Quan hệ với Manager để UI vẽ đúng hình học.
    pub relation: AgentRelationDto,
}

/// Danh sách agent đã được lọc theo RBAC của người gọi.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AgentListResponse {
    /// Các agent mà vai trò của người gọi được phép thấy.
    pub agents: Vec<AgentReportDto>,
    /// Vai trò đã resolve của người gọi, để UI giải thích vì sao chỉ thấy phần này.
    pub viewer_role: String,
}

/// Run đang chạy trong snapshot.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RunningInfo {
    pub session_id: i64,
    pub run_id: String,
    /// Role sở hữu run; `null` khi RBAC tắt.
    pub role: Option<String>,
    /// Kế hoạch bước mới nhất của run (D25); rỗng khi model chưa gọi `update_plan`.
    pub plan: Vec<PlanStepDto>,
}

/// Một bước kế hoạch (D25). Snapshot ghi đè toàn bộ — client thay danh sách cũ.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PlanStepDto {
    pub title: String,
    pub status: PlanStepStatusDto,
}

/// Trạng thái một bước kế hoạch (D25).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PlanStepStatusDto {
    Pending,
    InProgress,
    Done,
}

impl PlanStepDto {
    /// Quy đổi từ kiểu lõi — một chỗ duy nhất để không lệch từ vựng serde.
    pub(super) fn from_core(step: bean_types::PlanStep) -> Self {
        Self {
            title: step.title,
            status: match step.status {
                bean_types::PlanStepStatus::Pending => PlanStepStatusDto::Pending,
                bean_types::PlanStepStatus::InProgress => PlanStepStatusDto::InProgress,
                bean_types::PlanStepStatus::Done => PlanStepStatusDto::Done,
            },
        }
    }
}

/// Confirm đang chờ trong snapshot.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PendingConfirm {
    pub confirm_id: String,
    pub session_id: i64,
    pub run_id: String,
    pub prompt: String,
    pub risk: RiskDto,
    pub allow_session_option: bool,
    /// (D32) Có được hiện nút "Luôn cho phép (project)" không.
    pub allow_project_option: bool,
    pub timeout_seconds: u32,
    /// Role của agent đang chờ duyệt; `null` khi RBAC tắt.
    pub role: Option<String>,
}

/// Ảnh đính kèm `ClientMsg::Start` (gửi ảnh từ chat).
///
/// Client đã downscale về JPEG (cạnh dài ~1568px) và mã hoá base64; `sha256` do
/// client tính nhưng server **không tin** — server giải mã lại và tự tính lại hash
/// trước khi dựng [`bean_types::ImageBlock`] (audit cần tham chiếu đúng byte thật).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ImageDto {
    /// MIME — chỉ nhận `image/png` \| `image/jpeg` \| `image/webp`.
    pub media_type: String,
    /// Ảnh đã mã hoá base64 (chuỗi thuần, không có prefix `data:`).
    pub data: String,
}

/// Message client gửi lên WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ClientMsg {
    Start {
        session_id: i64,
        text: String,
        /// (M27) Lượt bắt nguồn từ nút mic push-to-talk — Router sẽ giới hạn Safe-only.
        #[serde(default)]
        voice: bool,
        /// Ảnh đính kèm tin nhắn (gửi ảnh từ chat); bỏ qua khi gửi thuần chữ.
        #[serde(default)]
        #[ts(optional)]
        image: Option<ImageDto>,
        /// (D30) Chạy lượt này ở plan mode: chặn tool ghi đến khi kế hoạch được
        /// duyệt qua `request_plan_approval`.
        #[serde(default)]
        plan_mode: bool,
    },
    Cancel {
        session_id: i64,
    },
    Confirm {
        confirm_id: String,
        decision: DecisionDto,
    },
    Ping,
}

/// Message server gửi qua WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ServerMsg {
    Sync {
        running: Vec<RunningInfo>,
        pending_confirms: Vec<PendingConfirm>,
    },
    Queued {
        session_id: i64,
        run_id: String,
        position: u32,
    },
    Text {
        session_id: i64,
        run_id: String,
        text: String,
    },
    TextDelta {
        session_id: i64,
        run_id: String,
        text: String,
        index: u32,
        reset: bool,
    },
    /// Văn bản suy luận (reasoning/thinking) đang chạy — chỉ hiển thị live,
    /// không nằm trong câu trả lời cuối.
    ReasoningDelta {
        session_id: i64,
        run_id: String,
        text: String,
        index: u32,
        reset: bool,
    },
    ToolStart {
        session_id: i64,
        run_id: String,
        id: String,
        tool: String,
        summary: String,
        args_preview: String,
    },
    ToolEnd {
        session_id: i64,
        run_id: String,
        id: String,
        ok: bool,
        output_preview: String,
    },
    /// (D25) Kế hoạch bước của lượt vừa được model cập nhật. Snapshot ghi đè —
    /// client thay toàn bộ danh sách bước của run.
    Plan {
        session_id: i64,
        run_id: String,
        steps: Vec<PlanStepDto>,
    },
    ConfirmRequest {
        session_id: i64,
        run_id: String,
        confirm_id: String,
        prompt: String,
        risk: RiskDto,
        allow_session_option: bool,
        /// (D32) Có được hiện nút "Luôn cho phép (project)" không.
        allow_project_option: bool,
        timeout_seconds: u32,
        /// Role của agent đang chờ duyệt; `null` khi RBAC tắt.
        role: Option<String>,
    },
    ConfirmResolved {
        confirm_id: String,
        outcome: String,
    },
    Final {
        session_id: i64,
        run_id: String,
        message_id: i64,
        /// (M27) Văn bản câu trả lời cuối — client dùng để gọi TTS khi lượt là voice.
        text: String,
    },
    /// (M27) Voice response: audio base64 encoded.
    VoiceResponse {
        session_id: i64,
        run_id: String,
        /// Audio base64 encoded.
        audio_base64: String,
        /// MIME type của audio (ví dụ `audio/mpeg`, `audio/wav`).
        mime: String,
    },
    Error {
        session_id: Option<i64>,
        run_id: Option<String>,
        code: String,
        message: String,
    },
    Notification {
        session_id: i64,
        message_id: i64,
    },
    Pong,
}

// ───────────────────────────── Tools (read-only) ────────────────────────────

/// Một tool đã đăng ký trong registry, phục vụ màn **Tools**.
///
/// # Vì sao `risk` là mức *khởi điểm*
///
/// `Tool::risk` nhận `args` — một số tool đổi mức rủi ro **theo tham số**
/// (`run_shell` với lệnh nguy hiểm là `Dangerous`, với `ls` là `Confirm`).
/// Ở đây không có lời gọi thật nào để xét, nên dùng tham số rỗng — cùng cách
/// `bean_core::mcp_server::gate::expose_gate` đang dùng, để hai nơi không lệch nhau.
/// UI vì thế phải hiển thị nhãn "mức rủi ro mặc định", không khẳng định mọi lời
/// gọi đều ở mức đó.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolDto {
    /// Tên tool đúng như model nhìn thấy (`read_file`, `mcp__<server>__<tool>`).
    pub name: String,
    /// Mô tả tool — chính là text gửi cho model, nên màn Tools là nơi duy nhất
    /// người dùng đọc được "Bean tự hiểu tool này để làm gì".
    pub description: String,
    /// Mức rủi ro với tham số rỗng (xem docs ở [`ToolDto`]).
    pub risk: RiskDto,
    /// `"builtin"` hoặc `"mcp"`.
    pub source: String,
    /// Tên MCP server khi `source = "mcp"`; `None` với tool built-in.
    pub mcp_server: Option<String>,
    /// Tag RBAC mà role phải giữ **ít nhất một** để thấy/gọi tool. Rỗng ⇒ tool
    /// untagged: mọi role đã cấp quyền đều thấy (role `no-access` vẫn không thấy).
    pub required_tags: Vec<String>,
    /// Tag bổ sung (`also_visible_to`): mở một tool untagged cho role cụ thể (M24).
    pub extra_tags: Vec<String>,
    /// Tool trả nội dung từ nguồn ngoài lõi và được bọc `<untrusted_content>`
    /// (mục 15.4) — lý do nó có thể dẫn tới prompt injection.
    pub untrusted: bool,
    /// Tool đang bật không? `false` = quản trị viên đã tắt runtime: tool bị ẩn khỏi
    /// payload model và lời gọi bị chặn ở tầng thực thi (khoá theo tên trong DB).
    pub enabled: bool,
}

/// Response của `GET /api/tools`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolListResponse {
    /// Tool mà **người gọi** được thấy, đã sort theo tên.
    ///
    /// Lọc xảy ra ở server trước khi serialise: tool bị chặn không xuất hiện
    /// trong payload (RBAC không phải việc của UI — xem `list_agents`).
    pub tools: Vec<ToolDto>,
    /// Tổng số tool đã đăng ký, kể cả tool người gọi không được thấy.
    pub total: usize,
    /// Role của người gọi — UI dùng để giải thích vì sao danh sách bị cắt.
    pub viewer_role: String,
    /// RBAC có bật không (`agent.user_roles` khác rỗng). `false` ⇒ một người dùng,
    /// mọi tool đều thấy.
    pub rbac_enabled: bool,
}

/// Request của `PUT /api/tools/{name}/enabled` (runtime toggle từ màn Tools).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolToggleRequest {
    /// `true` = bật lại (xoá override), `false` = tắt (ghi override).
    pub enabled: bool,
}

/// Response của `PUT /api/tools/{name}/enabled`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ToolToggleResponse {
    pub name: String,
    pub enabled: bool,
}

// ──────────────────────── Project allowlist (D32) ──────────────────────────

/// Một dòng "Luôn cho phép (project)" — tool `Confirm` đã được duyệt bền vững
/// cho project, sống qua restart (bảng `project_tool_allows`).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProjectAllowDto {
    /// Project profile được hưởng allowlist.
    pub project: String,
    /// Tên tool được phép.
    pub tool: String,
    /// RFC3339 lúc được duyệt.
    pub created_at: String,
    /// Ai đã duyệt (actor, ví dụ `web:admin`).
    pub created_by: String,
}

/// Response của `GET /api/project-allows`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProjectAllowListResponse {
    /// Danh sách allowlist, sort theo (project, tool).
    pub allows: Vec<ProjectAllowDto>,
}

/// Response của `DELETE /api/project-allows/{tool}?project=…`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProjectAllowRevokeResponse {
    /// `true` khi có dòng bị xoá; `false` khi không tìm thấy (idempotent).
    pub revoked: bool,
}

/// Query của `DELETE /api/project-allows/{tool}`.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct ProjectAllowRevokeQuery {
    /// Project profile cần thu hồi (bắt buộc, không rỗng).
    pub project: Option<String>,
}

// ───────────────────────────── MCP servers (read-only) ──────────────────────

/// Một `[[mcp_servers]]` kèm trạng thái kết nối **suy ra từ registry**.
///
/// # Trạng thái lấy từ đâu
///
/// `McpRuntime` giữ connection nhưng không expose trạng thái, và thêm API đó sẽ
/// chạm vào đường khởi động. Trong khi đó `McpRuntime::register_server` chỉ đăng
/// ký tool **sau khi** initialize + discovery thành công, nên "có bao nhiêu tool
/// `mcp__<server>__*` trong registry" là bằng chứng trung thực nhất: `> 0` nghĩa
/// là server đã nói chuyện được với Bean.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct McpServerDto {
    /// Tên server (tiền tố `mcp__<name>__`).
    pub name: String,
    /// Lệnh khởi chạy — có thể là `docker run …` để bọc server không tin cậy.
    pub command: String,
    /// Tham số dòng lệnh.
    pub args: Vec<String>,
    /// `true` ⇒ tool của server hạ xuống `Safe`; `false` ⇒ mọi tool là `Confirm`.
    pub trusted: bool,
    /// Trần thời gian cho **một lần gọi tool** của server này (giây).
    pub call_timeout_seconds: Option<u32>,
    /// Tag RBAC áp cho mọi tool của server (M22).
    pub required_tags: Vec<String>,
    /// Số tool của server đang có trong registry (0 ⇒ chưa kết nối hoặc không có tool).
    pub tool_count: usize,
    /// `tool_count > 0`: server đã kết nối và discovery thành công.
    pub connected: bool,
}

/// Response của `GET /api/mcp`.
///
/// **Không** chứa `env`: giá trị biến môi trường của MCP server là secret (mục 15.6),
/// và ngay tên biến cũng gợi ý loại credential đang dùng — UI không cần chúng.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct McpServerListResponse {
    /// Danh sách server theo thứ tự khai báo trong `bean.toml`.
    pub servers: Vec<McpServerDto>,
}

// ───────────────────────────── Usage (read-only) ────────────────────────────

/// Token đã dùng trong **một ngày** (chốt UTC — cùng khoá với bảng `usage_by_role`).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UsageDayDto {
    /// Ngày dạng `YYYY-MM-DD`.
    pub day: String,
    /// Token đầu vào.
    pub input_tokens: u64,
    /// Token đầu ra.
    pub output_tokens: u64,
    /// Tổng hai chiều — so với `daily_token_budget` để tính mức đã dùng.
    pub total_tokens: u64,
}

/// Query của `GET /api/usage`.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct UsageQuery {
    /// Số ngày gần nhất (tính cả hôm nay). Mặc định 14, tối đa 31 — biểu đồ
    /// theo ngày không cần dài hơn, và mỗi ngày là một query SQLite.
    #[serde(default)]
    pub days: Option<i64>,
}

/// Response của `GET /api/usage`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UsageListResponse {
    /// Các ngày gần nhất theo thứ tự **tăng dần** (ngày cũ nhất trước).
    pub days: Vec<UsageDayDto>,
    /// Ngân sách token/ngày (`security.daily_token_budget`).
    pub daily_token_budget: u64,
    /// Token đã dùng hôm nay — bằng phần tử cuối của `days` khi hôm nay có dữ liệu.
    pub today_tokens: u64,
}
// ───────────────────────────── System / config (read-only) ──────────────────

/// Thông tin sandbox (`[security.sandbox]`) cho màn Status.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SandboxDto {
    /// `"docker"` hoặc `"host"` — `host` nghĩa là **mọi** lệnh shell là `Dangerous`.
    pub mode: String,
    /// Image dùng cho container sandbox.
    pub image: String,
    /// Container có được ra mạng không (mặc định: không).
    pub network: bool,
    /// Trần bộ nhớ (`docker --memory`).
    pub memory: String,
    /// Số CPU được dùng.
    pub cpus: f32,
    /// Trần số tiến trình (chống fork bomb).
    pub pids_limit: u32,
    /// Thời gian tối đa cho một lệnh shell (giây).
    pub timeout_seconds: u64,
}

/// Một role trong `[[roles]]` — màn Status giải thích RBAC bằng dữ liệu thật.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RoleDto {
    /// Tên role.
    pub name: String,
    /// Tag được cấp (`["*"]` = toàn quyền).
    pub tool_tags: Vec<String>,
    /// Tag bị **cấm cứng** (four-eyes, M21.6).
    pub forbid_tags: Vec<String>,
    /// Danh sách trắng tag — rỗng ⇒ không giới hạn (M24).
    pub allowed_tool_tags: Vec<String>,
    /// (M40/D37) Profile provider chuyên trách của role; `null` = dùng provider toàn cục.
    #[serde(default)]
    pub provider: Option<String>,
    /// (M40/D37) Model chuyên trách của role; `null` = dùng model mặc định của provider.
    #[serde(default)]
    pub model: Option<String>,
}

/// Request tạo role mới — `POST /api/settings/roles`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RoleCreateRequest {
    /// Tên role (kebab-case, không trùng).
    pub name: String,
    /// Tag được cấp.
    #[serde(default)]
    pub tool_tags: Vec<String>,
    /// Tag bị cấm cứng.
    #[serde(default)]
    pub forbid_tags: Vec<String>,
    /// Danh sách trắng tag.
    #[serde(default)]
    pub allowed_tool_tags: Vec<String>,
    /// Ghi đè context budget cho role này.
    #[serde(default)]
    pub context_budget_tokens: Option<u32>,
    /// Ghi đè daily token budget cho role này.
    #[serde(default)]
    pub daily_token_budget: Option<u64>,
    /// (M40/D37) Profile provider chuyên trách; `null` = dùng provider toàn cục.
    #[serde(default)]
    pub provider: Option<String>,
    /// (M40/D37) Model chuyên trách; phải nằm trong `allowed_models` của profile.
    #[serde(default)]
    pub model: Option<String>,
    /// Mật khẩu tài khoản (step-up D19.5).
    pub password: String,
}

/// Request sửa role — `PUT /api/settings/roles/{name}`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RoleUpdateRequest {
    /// Tag được cấp (ghi đè toàn bộ).
    #[serde(default)]
    pub tool_tags: Vec<String>,
    /// Tag bị cấm cứng (ghi đè toàn bộ).
    #[serde(default)]
    pub forbid_tags: Vec<String>,
    /// Danh sách trắng tag (ghi đè toàn bộ).
    #[serde(default)]
    pub allowed_tool_tags: Vec<String>,
    /// Ghi đè context budget.
    #[serde(default)]
    pub context_budget_tokens: Option<u32>,
    /// Ghi đè daily token budget.
    #[serde(default)]
    pub daily_token_budget: Option<u64>,
    /// (M40/D37) Profile provider chuyên trách; `null` = dùng provider toàn cục.
    #[serde(default)]
    pub provider: Option<String>,
    /// (M40/D37) Model chuyên trách; phải nằm trong `allowed_models` của profile.
    #[serde(default)]
    pub model: Option<String>,
    /// Mật khẩu tài khoản (step-up D19.5).
    pub password: String,
}

/// Request gán identity → role — `POST /api/settings/roles/assignments`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RoleAssignmentsRequest {
    /// Map `user_id` (`web:admin`, `telegram:123`…) → tên role.
    pub user_roles: std::collections::BTreeMap<String, String>,
    /// Mật khẩu tài khoản (step-up D19.5).
    pub password: String,
}

/// Request xoá role — `DELETE /api/settings/roles/{name}` (password qua query).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RoleDeleteRequest {
    /// Mật khẩu tài khoản (step-up D19.5).
    pub password: String,
}

/// Response chung cho mutation role — trả snapshot roles mới + cờ restart.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RoleMutateResponse {
    /// Danh sách role sau khi ghi đĩa.
    pub roles: Vec<RoleDto>,
    /// Map identity → role (`agent.user_roles`) sau khi ghi đĩa.
    pub user_roles: std::collections::BTreeMap<String, String>,
    /// RBAC có bật không.
    pub rbac_enabled: bool,
    /// Cần restart Bean để áp dụng (luôn `true` vì role thay đổi config RAM).
    pub restart_required: bool,
}

/// Kênh web (`[web]`) — chỉ những thứ người vận hành cần biết, không có secret.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WebChannelDto {
    /// Bật hay tắt.
    pub enabled: bool,
    /// Địa chỉ bind (`127.0.0.1:7878` = chỉ máy chủ).
    pub bind: String,
    /// Cho phép bind ngoài loopback — khi `true` phải đặt sau reverse proxy TLS.
    pub allow_remote: bool,
    /// TTL của phiên đăng nhập (giờ).
    pub session_ttl_hours: u32,
}

/// Kênh Telegram (`[telegram]`) — **không bao giờ** chứa token.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TelegramChannelDto {
    /// Bật hay tắt.
    pub enabled: bool,
    /// Số user id trong allowlist (id cụ thể không cần cho màn trạng thái).
    pub allowed_users: usize,
    /// Giới hạn số tin mỗi phút cho mỗi chat.
    pub rate_limit_per_minute: u32,
}

/// Response của `GET /api/system` — cấu hình **đã khử secret** để hiển thị.
///
/// Bất biến: endpoint này **không** trả API key, bot token, MCP `env`, hay đường dẫn
/// `bean.toml`. `api_key_env` là **tên biến môi trường**, không phải giá trị (mục 15.6).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SystemResponse {
    /// Tên agent (`agent.agent_name`).
    pub agent_name: String,
    /// Thư mục làm việc — mọi thao tác file bị jail trong đây.
    pub workspace: String,
    /// Múi giờ IANA dùng cho cron và lịch hẹn.
    pub timezone: String,
    /// Provider LLM (`anthropic` | `openai_compat`).
    pub provider: String,
    /// Model đang dùng.
    pub model: String,
    /// Tên biến môi trường chứa API key (**không** phải key).
    pub api_key_env: String,
    /// Trần token mỗi lượt gọi.
    pub max_tokens: u32,
    /// Ngân sách token cho context gửi model.
    pub context_budget_tokens: u32,
    /// Trần số bước của một run.
    pub max_steps: u32,
    /// Trần thời gian cho mỗi tool call (giây).
    pub tool_timeout_seconds: u64,
    /// Nhóm tool đang bật (`[tools].enabled`).
    pub tool_groups: Vec<String>,
    /// Project profile; rỗng ⇒ chỉ có project `default`.
    pub projects: Vec<String>,
    /// Bảng role RBAC.
    pub roles: Vec<RoleDto>,
    /// RBAC có bật không.
    pub rbac_enabled: bool,
    /// Sandbox cho `run_shell`.
    pub sandbox: SandboxDto,
    /// Kênh web.
    pub web: WebChannelDto,
    /// Kênh Telegram.
    pub telegram: TelegramChannelDto,
    /// Learning loop (đề xuất skill nháp sau run) có bật không.
    pub learning_enabled: bool,
    /// Bean có đang làm MCP server cho client ngoài không (M25).
    pub mcp_server_enabled: bool,
    /// Số MCP client được phép gọi vào Bean (M25).
    pub mcp_clients: usize,
    /// Tool browser (M26) có bật không.
    pub browser_enabled: bool,
}

// ──────────────────────── Voice: push-to-talk STT/TTS (M27) ──────────────────

/// `GET /api/voice` — trạng thái tính năng voice để UI quyết định có hiện nút mic.
///
/// Không lộ secret: chỉ trả **có bật hay không**, provider, ngôn ngữ và trần ký tự
/// TTS. Tên biến môi trường của API key cũng không cần thiết cho UI.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct VoiceStatusResponse {
    /// Voice đang có hiệu lực lúc chạy: provider đã dựng được **và** chưa bị tắt qua UI.
    /// UI dùng để ẩn/hiện nút mic.
    pub enabled: bool,
    /// Provider STT/TTS đã dựng được và sẵn sàng. `false` ⇒ UI hiện form cấu hình
    /// thay vì toggle — hoàn thiện tại chỗ (provider/key/ngôn ngữ) rồi `PATCH` lại,
    /// không cần sửa `bean.toml` hay khởi động lại.
    pub configured: bool,
    /// Nhà cung cấp STT/TTS (`local` | `api`).
    pub provider: String,
    /// Mã ngôn ngữ ISO gửi cho STT/TTS (`vi`, `en`...).
    pub language: String,
    /// Trần ký tự gửi đi TTS.
    pub max_speak_chars: u32,
    /// `true` khi chế độ `api` đã có API key (lưu runtime qua UI hoặc biến môi trường).
    /// Chỉ cờ trạng thái — không bao giờ trả giá trị key.
    pub api_key_set: bool,
    /// Voice ID mặc định đang có hiệu lực (tiếng Anh + fallback). Không phải secret nên
    /// trả nguyên giá trị để UI hiển thị trong form cấu hình.
    pub tts_voice_id: String,
    /// Voice ID cho văn bản tiếng Việt đang có hiệu lực; rỗng = dùng giọng mặc định.
    pub tts_voice_vi: String,
}

/// `PATCH /api/voice` — bật/tắt voice runtime (màn Cài đặt), persist qua restart ở
/// `data.dir/voice-state.json`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct VoiceUpdateRequest {
    /// `true` = bật nút mic push-to-talk; `false` = tắt (ẩn mic, chặn STT/TTS).
    pub enabled: bool,
    /// Đổi nhà cung cấp STT/TTS (`local` | `api`); bỏ qua khi `None`. Đổi provider
    /// dựng lại provider ngay lúc chạy — không cần restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Đổi ngôn ngữ STT/TTS (ISO, vd `vi`); bỏ qua khi `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// API key cho chế độ `api`. Server persist vào `voice-state.json` (`0600`) và
    /// **không bao giờ trả lại** — GET chỉ báo `api_key_set`. Chuỗi rỗng = ý định xoá
    /// key đã lưu (fallback về biến môi trường nếu còn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Đổi voice ID mặc định (tiếng Anh + fallback); bỏ qua khi `None`. Bắt buộc
    /// không rỗng — TTS cần voice id hợp lệ trong URL gọi ElevenLabs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts_voice_id: Option<String>,
    /// Đổi voice ID cho văn bản tiếng Việt; bỏ qua khi `None`. Chuỗi rỗng = ý định
    /// xoá override đã lưu (câu tiếng Việt rơi về giọng mặc định).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts_voice_vi: Option<String>,
}

/// `POST /api/voice/transcribe` — audio gửi lên **dạng base64 trong JSON**.
///
/// # Vì sao base64 chứ không phải multipart
///
/// `request_guard` bắt buộc mọi request thay đổi dữ liệu phải có
/// `Content-Type: application/json` (mục 15.7 — chống CSRF). Giữ nguyên bất biến đó
/// quan trọng hơn việc tiết kiệm ~33% băng thông: clip push-to-talk chỉ dài vài
/// giây. Route `/voice/transcribe` được nới riêng lên `VOICE_TRANSCRIBE_BODY_BYTES`
/// (~3 phút WAV 16 kHz) vì bản PCM mới của client nặng hơn webm/opus cũ đáng kể.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct VoiceTranscribeRequest {
    /// Byte audio đã mã hoá base64 (webm/opus, wav...).
    pub audio_base64: String,
    /// MIME type của audio, ví dụ `audio/webm`.
    pub mime: String,
}

/// Kết quả STT.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct VoiceTranscribeResponse {
    /// Văn bản nhận dạng được.
    pub text: String,
}

/// `POST /api/voice/synthesize` — văn bản cần đọc thành tiếng.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct VoiceSynthesizeRequest {
    /// Văn bản cần đọc; server tự cắt theo `[voice].max_speak_chars`.
    pub text: String,
}

/// Kết quả TTS: audio trả về **dạng base64** để client dựng `Blob` và phát.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct VoiceSynthesizeResponse {
    /// Byte audio đã mã hoá base64 (MP3 từ ElevenLabs, WAV từ Piper).
    pub audio_base64: String,
    /// MIME type để trình duyệt biết cách phát, ví dụ `audio/mpeg`.
    pub mime: String,
}

// ---------------------------------------------------------------------------
// Màn Cài đặt thống nhất (M29 mục 8.1): bảng thiết lập + secret slot + probe.
// Nguồn sự thật của schema là `bean-settings::SETTINGS`; ở đây chỉ là DTO hiển thị.
// ---------------------------------------------------------------------------

/// Một khoá thiết lập trong bảng M29 — mọi trường đều hiển thị được: giá trị không
/// bao giờ là secret (secret đi qua `/api/secrets`, chỉ có cờ `set`).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SettingDto {
    /// Đường dẫn khoá, ví dụ `agent.timezone`.
    pub key: String,
    /// Giá trị hiện có hiệu lực (đã gộp state runtime).
    pub value: String,
    /// Nguồn của giá trị (`default` | `bean.toml` | `llm-state.json` | `voice-state.json`).
    pub source: String,
    /// Tầng theo D19.4 (`A` = UI + CLI, `B` = chỉ CLI tương tác).
    pub tier: String,
    /// `hot` (hiệu lực ngay) hoặc `restart` (phải `beanctl restart`).
    pub apply: String,
    /// Kiểu dữ liệu (`bool`, `u32`, `str`, `str_list`…).
    pub kind: String,
    /// `false` (tầng B) ⇒ UI chỉ xem và gợi ý lệnh `bean config set`.
    pub editable_in_ui: bool,
    /// `true` khi khoá `apply = restart` nhưng giá trị trên đĩa **chưa** trùng giá
    /// trị đang chạy — banner "cần restart" chỉ hiện với khoá thật sự chờ (D21.7).
    pub pending: bool,
    /// Mô tả tiếng Việt (ngôn ngữ mặc định của UI).
    pub desc_vi: String,
    /// Mô tả tiếng Anh.
    pub desc_en: String,
}

/// `GET /api/settings` — toàn bộ bảng thiết lập + trạng thái ghi của server.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SettingsListResponse {
    /// Bảng thiết lập, đã sắp theo đường dẫn (thứ tự của `SETTINGS`).
    pub settings: Vec<SettingDto>,
    /// `false` khi server không biết đường dẫn `bean.toml` (`chat`/`--fake-llm`) —
    /// PATCH sẽ trả `config_readonly`, UI khoá form.
    pub writable: bool,
}

/// `PATCH /api/settings` — ghi một khoá tầng A; giá trị là **chuỗi** và được
/// `parse_value` parse theo kiểu của khoá (giống CLI `bean config set`).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SettingsPatchRequest {
    /// Đường dẫn khoá, phải có trong bảng thiết lập.
    pub key: String,
    /// Giá trị dạng chuỗi; rỗng với `OptStr` nghĩa là xoá ghi đè.
    pub value: String,
}

/// Kết quả ghi một khoá thiết lập.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SettingsPatchResponse {
    /// Khoá vừa ghi.
    pub key: String,
    /// `hot` hoặc `restart` — UI hiện banner restart khi cần.
    pub apply: String,
    /// Nguồn của giá trị sau khi ghi.
    pub source: String,
    /// `true` ⇒ phải `beanctl restart` mới có hiệu lực.
    pub restart_required: bool,
}

/// Một secret slot — **không bao giờ** có trường giá trị: chỉ cờ `set`, tên nguồn
/// và cờ bị env che (K28: env thắng `secrets.env`, dễ đoán sai).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SecretSlotDto {
    /// Tên biến môi trường, ví dụ `ANTHROPIC_API_KEY`.
    pub name: String,
    /// Các nơi dùng, ví dụ `llm: openrouter` (nhiều nơi dùng chia sẻ thì nối bằng dấu phẩy).
    pub label: String,
    /// Nhóm hiển thị (`llm` | `voice` | `telegram` | `search` | `billing` | `marketing`).
    pub group: String,
    /// `true` khi đã đặt ở **bất kỳ** nguồn nào (env hoặc `secrets.env`).
    pub set: bool,
    /// Nguồn thắng (`env` | `secrets_env` | `unset`) theo thứ tự D19.3.
    pub source: String,
    /// `true` khi cả env lẫn `secrets.env` đều có giá trị và env đang thắng — đổi
    /// env mà không có tác dụng là bẫy K28, UI cần cảnh báo.
    pub shadowed_by_env: bool,
}

/// `GET /api/secrets` — danh sách slot, không có giá trị.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SecretsListResponse {
    /// Slot dẫn xuất từ cấu hình, sắp theo tên.
    pub slots: Vec<SecretSlotDto>,
}

/// `PUT /api/secrets/{name}` — giá trị mới + mật khẩu hiện tại (step-up, D19.5).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SecretPutRequest {
    /// Giá trị secret, chỉ đi qua request đúng một lần và không bao giờ được trả lại.
    pub value: String,
    /// Mật khẩu hiện tại để xác minh step-up.
    pub password: String,
}

/// `DELETE /api/secrets/{name}` — xoá giá trị khỏi `secrets.env`, cần step-up.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SecretDeleteRequest {
    /// Mật khẩu hiện tại để xác minh step-up.
    pub password: String,
}

/// Kết quả ghi/xoá secret — chỉ trạng thái, không giá trị.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SecretMutateResponse {
    /// Đã ghi (hoặc xoá) thành công.
    pub ok: bool,
    /// Tên slot đã thao tác.
    pub name: String,
    /// Nguồn sau thao tác (`secrets_env` khi ghi thành công, `unset` khi không còn gì).
    pub source: String,
}

/// `POST /api/settings/test/{target}` — kết quả probe dùng chung với `bean doctor
/// --online` (M29 mục 8.1): cùng một nguồn sự thật `bean-settings::probe`.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SettingsTestResponse {
    /// Target đã kiểm tra (`llm` | `voice` | `telegram` | `search`).
    pub target: String,
    /// `ok` | `warn` | `error`.
    pub level: String,
    /// Thông điệp đã redact (không secret, không URL chứa token).
    pub message: String,
    /// Gợi ý xử lý khi có vấn đề.
    pub hint: Option<String>,
}

/// `GET /api/settings/lan-access` — trạng thái truy cập mạng LAN (D21.x).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LanAccessDto {
    /// `"loopback"` (mặc định, chỉ máy local) hoặc `"lan"` (mở cho mạng nội bộ).
    pub mode: String,
    /// IPv4 LAN dò được trên máy server (UDP connect, không gửi packet), nếu có.
    pub lan_ip: Option<String>,
    /// Cổng HTTP hiện hành của server.
    pub port: u16,
    /// URL dùng khi bật LAN (`http://{lan_ip}:{port}`); `None` ở chế độ loopback.
    pub url: Option<String>,
}

/// `POST /api/settings/lan-access` — bật/tắt truy cập LAN (D21.x): yêu cầu mật
/// khẩu hiện tại (step-up như secrets D19.5).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LanAccessRequest {
    /// `true` = mở bind `0.0.0.0` + `public_origin` theo IP LAN; `false` = về loopback.
    pub enabled: bool,
    /// Mật khẩu hiện tại để xác minh step-up.
    pub password: String,
}

/// Kết quả ghi LAN access — trạng thái sau ghi (như GET) + cờ restart.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LanAccessMutateResponse {
    /// Trạng thái LAN access sau khi ghi.
    pub access: LanAccessDto,
    /// `false` khi hot rebind (D21.7) áp dụng thành công — có hiệu lực ngay.
    /// `true` khi bind mới thất bại (listener cũ được khôi phục); cấu hình đã ghi
    /// đĩa và sẽ hiệu lực sau `scripts/beanctl restart`.
    pub restart_required: bool,
}

/// `GET /api/settings/host-mode` — trạng thái sandbox mode + step-up mật khẩu OS
/// (D22.2). Mode là khoá tầng B; sau toggle, mode được hot-swap qua watch cell
/// (D22.5b) — UI hiển thị banner `pending` từ cặp `mode`/`running_mode` chỉ khi
/// hot-swap không áp dụng được (restart_required).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HostModeDto {
    /// Mode ghi trên đĩa (sẽ hiệu lực): `"docker"` | `"host"`.
    pub mode: String,
    /// Mode tiến trình đang dùng (watch cell hiện hành — hot-swap D22.5b).
    pub running_mode: String,
    /// `true` khi Apply cần mật khẩu OS. Không xác định được trạng thái tài khoản
    /// (lệnh `passwd -S`/FFI lỗi) ⇒ `true` — fail-closed; máy không đặt mật khẩu
    /// tài khoản ⇒ `false`, bỏ qua step-up (máy cá nhân không khóa màn hình).
    pub os_password_required: bool,
    /// `mode != running_mode` — có thay đổi chưa áp dụng, cần restart Bean.
    pub pending: bool,
}

/// `POST /api/settings/host-mode` — bật/tắt host mode. `os_password` bắt buộc khi
/// GET trả `os_password_required = true` và request **có** ghi đĩa (khác mode
/// hiện tại); thiếu/sai → 401.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct HostModeRequest {
    /// `true` = tắt sandbox, `run_shell` chạy trực tiếp trên máy; `false` = về
    /// sandbox cấu hình (`docker`/`host` tùy `security.sandbox.*`).
    pub enabled: bool,
    /// Mật khẩu tài khoản OS của tiến trình Bean (step-up D22.2). Không gửi khi
    /// máy không đặt mật khẩu.
    #[serde(default)]
    pub os_password: Option<String>,
}

/// Kết quả ghi host mode: mode mới trên đĩa + cờ restart. No-op (mode đĩa đã
/// bằng desired) → `restart_required = false`, không đụng mật khẩu.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HostModeMutateResponse {
    /// Mode ghi trên đĩa sau khi POST.
    pub mode: String,
    /// `false` khi đã hot-swap cell nóng (D22.5b) — mode mới áp dụng NGAY cho
    /// mọi tool call sau đó; `true` khi không còn receiver (registry đã tháo) —
    /// cấu hình đã ghi đĩa, cần `scripts/beanctl restart` để mode mới chạy.
    pub restart_required: bool,
}

/// `GET /api/update/check` — kiểm tra bản mới trên GitHub Releases (M30) khi
/// người dùng bấm nút trong Cài đặt → Nâng cao. Chỉ hỏi, không tải/cài gì;
/// self-update chỉ qua CLI `bean update` (D23.6). Admin-only khi RBAC bật.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct UpdateCheckDto {
    /// Phiên bản binary đang chạy (`CARGO_PKG_VERSION`).
    pub current_version: String,
    /// Tag bản stable mới nhất, đã bỏ tiền tố `v` (ví dụ `0.2.0`) — đồng nhất
    /// với `current_version`; UI tự thêm `v` khi hiển thị.
    pub latest_version: String,
    /// `latest_version` so hơn `current_version` — đã so semver-đơn giản ở lõi.
    pub update_available: bool,
    /// Trang release trên GitHub để xem ghi chú đầy đủ.
    pub release_url: String,
    /// Ghi chú release (body, cắt ~1000 ký tự) — có thể rỗng.
    pub notes: String,
    /// Tên artifact cho nền tảng của server (ví dụ
    /// `bean-x86_64-unknown-linux-gnu.tar.gz`); `null` khi nền tảng chưa được
    /// build trong workflow — UI hiện cảnh báo phải tải tay.
    pub artifact: Option<String>,
}

// ───────────────── Web Push (VAPID) — thông báo khi tab đã đóng ─────────────

/// `GET /api/push/key` — public key VAPID (base64url, 65 byte uncompressed) để
/// trình duyệt gọi `pushManager.subscribe({ applicationServerKey })`. Đây là
/// giá trị công khai, không phải secret.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PushKeyResponse {
    /// Public key VAPID dạng base64url no-pad.
    pub public_key: String,
}

/// Cặp khóa ECDH của subscription do trình duyệt sinh (`subscription.keys` theo
/// chuẩn Push API).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PushKeysDto {
    /// Public key P-256 uncompressed của trình duyệt (base64url).
    pub p256dh: String,
    /// Auth secret 16 byte (base64url) cho HKDF của ECE.
    pub auth: String,
}

/// `POST /api/push/subscribe` — đăng ký subscription; đăng ký lại cùng endpoint
/// cập nhật key (UPSERT), số lỗi server-side được giữ nguyên.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PushSubscribeRequest {
    /// URL push service của trình duyệt (FCM/Mozilla autopush...). Chỉ nhận `https`.
    pub endpoint: String,
    /// Cặp khóa ECDH để mã hoá payload.
    pub keys: PushKeysDto,
}

/// `POST /api/push/unsubscribe` — gỡ một subscription theo endpoint.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PushUnsubscribeRequest {
    /// Endpoint đã đăng ký.
    pub endpoint: String,
}

/// Một subscription đã lưu (trạng thái runtime của server) cho UI hiển thị.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct PushSubscriptionDto {
    /// Định danh ngắn ổn định (hash SHA-256 của endpoint) — an toàn để hiển thị,
    /// không lộ URL subscription (chứa token định danh).
    pub label: String,
    /// User-Agent của trình duyệt lúc đăng ký (cắt ~200 ký tự).
    pub user_agent: String,
    /// Thời điểm đăng ký RFC3339 UTC.
    pub created_at: String,
    /// Số lần gửi lỗi liên tiếp; gửi thành công reset về 0.
    pub failure_count: u32,
}

/// `GET /api/push` — trạng thái Web Push + danh sách subscription đã đăng ký.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct PushStatusResponse {
    /// Khóa VAPID đã nạp/sinh được — `false` khi lỗi đĩa, UI sẽ tắt nút đăng ký.
    pub configured: bool,
    /// Public key VAPID (base64url); rỗng khi `configured = false`.
    pub public_key: String,
    /// Danh sách subscription, cũ nhất trước.
    pub subscriptions: Vec<PushSubscriptionDto>,
}

/// `POST /api/push/test` — gửi một thông báo thử tới mọi subscription.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct PushTestResponse {
    /// Số subscription nhận thành công.
    pub delivered: u32,
    /// Số subscription gửi lỗi (mạng/HTTP khác 2xx).
    pub failed: u32,
    /// Số subscription đã chết (404/410) và bị xoá khỏi store.
    pub removed: u32,
}

// ---------------------------------------------------------------------------
// Bean Streamer — proxy signaling cho trang Camera (D33.8)
// ---------------------------------------------------------------------------

/// SDP offer do trình duyệt sinh, forward nguyên văn tới relay
/// `POST http://{streamer.http}/api/offer`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct StreamerOfferRequest {
    /// Luôn `"offer"` — giá trị khác bị từ chối 400 ngay tại Bean, không rờ relay.
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    /// Nội dung SDP offer (văn bản).
    pub sdp: String,
    /// Camera muốn xem (`id` trong cameras.toml của relay); bỏ trống ⇒ camera
    /// đầu tiên (tương thích client cũ). Camera lạ ⇒ relay trả 404.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub camera: Option<String>,
}

/// SDP answer relay trả về sau khi nối camera; client đặt làm remote description.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StreamerAnswerResponse {
    /// Luôn `"answer"` khi thành công.
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    /// Nội dung SDP answer (văn bản, kèm candidate của relay).
    pub sdp: String,
}

/// Một camera đã cấu hình phía relay, nguồn `GET /api/streamer/cameras`
/// (proxy cùng nguồn gốc qua Bean — relay vẫn không-auth, D33.8).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StreamerCameraInfo {
    /// Định danh ngắn (`id` trong cameras.toml) — client gửi lại trong offer.
    pub id: String,
    /// Tên hiển thị cho người dùng.
    pub name: String,
    /// Đang có phiên stream phục vụ (một slot mỗi camera) — camera khác vẫn xem được.
    pub active: bool,
}

/// `GET /api/streamer/cameras` — danh sách camera đã cấu hình phía relay.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StreamerCamerasResponse {
    /// Camera theo thứ tự cấu hình trong cameras.toml của relay.
    pub cameras: Vec<StreamerCameraInfo>,
}

/// SDP offer do trình duyệt livestream sinh, forward nguyên văn tới bean-streamer
/// `POST http://{live.http}/api/live/offer`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LiveOfferRequest {
    /// Luôn `"offer"` — giá trị khác bị từ chối 400 ngay tại Bean.
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    /// Nội dung SDP offer (văn bản).
    pub sdp: String,
}

/// SDP answer bean-streamer trả về sau khi negotiate WebRTC offer; client đặt làm
/// remote description để bắt đầu gửi H.264 sendonly.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LiveAnswerResponse {
    /// Luôn `"answer"` khi thành công.
    #[serde(rename = "type")]
    #[ts(rename = "type")]
    pub kind: String,
    /// Nội dung SDP answer (văn bản, kèm candidate của bean-streamer).
    pub sdp: String,
}

/// `GET /api/live/settings` — cờ cấu hình RTMPS của bean-streamer cho trang
/// Livestream (M36.1). Đọc env file của relay nên hoạt động cả khi relay tắt.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct LiveRtmpSettingsResponse {
    /// Env của bean-streamer đã có `BEAN_LIVE_TIKTOK_RTMP_URL` khác rỗng —
    /// livestream có thể bắt đầu. Chỉ cờ trạng thái: giá trị URL (chứa stream
    /// key, D34.8) không bao giờ được trả về client.
    pub configured: bool,
}

/// `PUT /api/live/rtmp-url` — dán URL RTMPS (kèm stream key) ngay trên trang
/// Livestream thay vì sửa env file bằng tay. Admin + step-up mật khẩu (D19.5).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LiveRtmpUrlPutRequest {
    /// URL RTMPS đầy đủ kèm stream key (lấy từ TikTok LIVE Center…). Chỉ nhận
    /// `rtmp://` hoặc `rtmps://`; giá trị chỉ đi qua request đúng một lần và
    /// không bao giờ được log hay trả lại.
    pub url: String,
    /// Mật khẩu hiện tại để xác minh step-up.
    pub password: String,
}

/// Kết quả lưu URL RTMPS — chỉ trạng thái, không giá trị.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct LiveRtmpUrlPutResponse {
    /// Đã ghi env của bean-streamer (atomic, 0600).
    pub ok: bool,
    /// Dịch vụ đã khởi động lại thành công (`streamerctl restart`) — URL mới có
    /// hiệu lực ngay. `false` khi môi trường không có systemd (instabox): URL
    /// vẫn đã lưu bền, cần `streamerctl restart` tay.
    pub restarted: bool,
}

// ──────────────── M37: sổ tài khoản mạng xã hội (domain marketing) ────────────────

/// Một tài khoản MXH — **không có trường secret nào**: token chỉ tồn tại trong
/// `secrets.env` (M29), `credential_env` là tên biến để admin biết token nằm
/// đâu (giá trị không bao giờ trả về client).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialAccountDto {
    pub id: i64,
    /// `x` | `facebook` | `tiktok` | `youtube` (`SOCIAL_PLATFORMS`).
    pub platform: String,
    /// Tên hiển thị, ví dụ "X chính thức".
    pub label: String,
    /// @handle hoặc id trang/tài khoản.
    pub handle: String,
    /// Tên biến token trong `secrets.env`.
    pub credential_env: String,
    /// Đích đăng riêng (tuỳ chọn); rỗng ⇒ preset của nền tảng.
    pub endpoint: String,
    /// Ghi chú vận hành.
    pub notes: String,
    /// Bật = tool publish được dùng tài khoản này.
    pub enabled: bool,
    /// `true` khi slot token trong `secrets.env` đã có giá trị (tài khoản sẵn
    /// sàng đăng). `false` ⇒ cần Kết nối OAuth hoặc dán token thủ công.
    pub has_token: bool,
    /// `true` khi đã lưu Client ID/Secret — đủ điều kiện mở luồng Kết nối OAuth.
    pub has_client: bool,
    /// RFC3339 UTC.
    pub created_at: String,
    /// RFC3339 UTC.
    pub updated_at: String,
}

/// `GET /api/social/accounts` — toàn bộ tài khoản, nhóm theo nền tảng do UI tự ghép.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialAccountsListResponse {
    pub accounts: Vec<SocialAccountDto>,
}

/// `POST /api/social/accounts` — thêm tài khoản. Token/Client Secret chỉ đi qua
/// request đúng một lần, được ghi vào `secrets.env` rồi quên đi. Token được phép
/// bỏ trống — tài khoản tạo trước, kết nối OAuth sau từ danh sách.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialAccountCreateRequest {
    /// Nền tảng: một trong `SOCIAL_PLATFORMS`.
    pub platform: String,
    /// Tên hiển thị (1–120 ký tự).
    pub label: String,
    /// @handle hoặc id trang/tài khoản (tuỳ chọn, ≤ 120 ký tự).
    #[serde(default)]
    pub handle: String,
    /// Token truy cập của tài khoản (secret, ≤ 4096 ký tự); rỗng = chưa có.
    #[serde(default)]
    pub token: String,
    /// Client ID/App ID của app OAuth trên developer portal (≤ 512 ký tự,
    /// không khoảng trắng). Kết nối OAuth trong UI cần cặp này.
    #[serde(default)]
    pub client_id: String,
    /// Client Secret/App Secret (secret, ≤ 512 ký tự, không khoảng trắng).
    #[serde(default)]
    pub client_secret: String,
    /// Đích đăng riêng (tuỳ chọn, `http(s)://…`, ≤ 500 ký tự).
    #[serde(default)]
    pub endpoint: String,
    /// Ghi chú vận hành (tuỳ chọn, ≤ 500 ký tự, không chứa secret).
    #[serde(default)]
    pub notes: String,
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// `PATCH /api/social/accounts/:id` — sửa metadata/tật bật; `token` có mặt ⇒
/// ghi đè token hiện tại. `None` = giữ nguyên.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialAccountPatchRequest {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub handle: Option<String>,
    /// Token mới (tuỳ chọn — chỉ khi cần đổi key).
    #[serde(default)]
    pub token: Option<String>,
    /// Client ID mới; chuỗi rỗng = xoá, `None` = giữ nguyên.
    #[serde(default)]
    pub client_id: Option<String>,
    /// Client Secret mới; chuỗi rỗng = xoá, `None` = giữ nguyên.
    #[serde(default)]
    pub client_secret: Option<String>,
    /// Đích đăng riêng; chuỗi rỗng = xoá (dùng preset).
    #[serde(default)]
    pub endpoint: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// `DELETE /api/social/accounts/:id` — xoá tài khoản (và token trong
/// `secrets.env`) sau step-up.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialAccountDeleteRequest {
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// `POST /api/social/oauth/start` — sinh URL ủy quyền OAuth 2.0 cho một tài
/// khoản (PKCE S256 khi nền tảng hỗ trợ). Chưa ghi gì vào `secrets.env` nên
/// không cần step-up; hoàn tất ở `complete` mới đòi mật khẩu.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialOauthStartRequest {
    /// ID tài khoản trong sổ.
    pub account_id: i64,
    /// Callback URI đã đăng ký **chính xác** ở developer portal của nền tảng.
    pub redirect_uri: String,
}

/// URL ủy quyền để admin mở trong trình duyệt; `expires_in` là TTL của phiên
/// chờ callback (dán muộn hơn phải bắt đầu lại).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialOauthStartResponse {
    pub authorize_url: String,
    pub expires_in: u64,
}

/// `POST /api/social/oauth/complete` — dán lại URL callback (có `?code=...`);
/// server đổi code lấy token, ghi vào `secrets.env` (token + refresh).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialOauthCompleteRequest {
    /// ID tài khoản đã bắt đầu luồng (phải khớp phiên `start`).
    pub account_id: i64,
    /// Nguyên văn URL callback trên thanh địa chỉ trình duyệt.
    pub callback_url: String,
    /// Mật khẩu hiện tại để xác minh step-up (D19.5) — bước này ghi secret.
    pub password: String,
}

/// Kết quả kết nối — không bao giờ trả lại giá trị token.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialOauthCompleteResponse {
    /// Scope nền tảng cấp (chuỗi gốc, có thể rỗng).
    pub scope: String,
    /// Thời lượng token tính bằng giây; `0` khi nền tảng không báo.
    pub expires_in: u64,
}

/// Kết quả tạo/sửa tài khoản — trả bản ghi mới nhất (không secret).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialAccountMutationResponse {
    pub account: SocialAccountDto,
}

/// Kết quả xoá tài khoản.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct SocialDeleteResponse {
    pub ok: bool,
}

// ──────────────── M37 Phase 3: hàng đợi bài đăng mạng xã hội ──────────────

/// Một bài đăng trong hàng đợi (không có secret).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialPostDto {
    pub id: i64,
    pub account_id: i64,
    /// Nội dung bài đăng.
    pub text: String,
    /// Tiêu đề hiển thị trong UI (tuỳ chọn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// `draft` | `queued` | `published` | `failed`.
    pub status: String,
    /// Thời gian đăng dự kiến, RFC3339 UTC.
    pub scheduled_at: String,
    /// Thời gian đã đăng thật, RFC3339 UTC (null nếu chưa đăng).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub published_at: Option<String>,
    /// ID bài đăng trên nền tảng (trả về sau khi đăng thành công).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub platform_post_id: Option<String>,
    /// Lỗi khi đăng thất bại.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
    /// RFC3339 UTC.
    pub created_at: String,
    /// RFC3339 UTC.
    pub updated_at: String,
}

/// `GET /api/social/posts` — toàn bộ bài đăng trong hàng đợi.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct SocialPostsListResponse {
    pub posts: Vec<SocialPostDto>,
}

/// `POST /api/social/posts` — tạo bài đăng mới (draft).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialPostCreateRequest {
    /// ID tài khoản mạng xã hội (lấy từ /api/social/accounts).
    pub account_id: i64,
    /// Nội dung bài đăng (tối đa 2000 ký tự).
    pub text: String,
    /// Tiêu đề tuỳ chọn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// Thời gian đăng dự kiến, RFC3339 UTC.
    pub scheduled_at: String,
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// `PATCH /api/social/posts/:id` — sửa bài đăng (chỉ draft/failed).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialPostUpdateRequest {
    /// Đổi tài khoản đích (tuỳ chọn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub account_id: Option<i64>,
    /// Tiêu đề mới (tuỳ chọn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    /// Nội dung mới (tuỳ chọn; tối đa 2000 ký tự).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<String>,
    /// Giờ đăng mới, RFC3339 UTC (tuỳ chọn).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scheduled_at: Option<String>,
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// `POST /api/social/posts/:id/approve` — duyệt bài (draft/failed → queued).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SocialPostApproveRequest {
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// Kết quả xoá bài đăng.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct SocialPostDeleteResponse {
    pub ok: bool,
}

// ---------------------------------------------------------------------------
// M39 — Phần cứng (chỉ đọc): mirror các kiểu của `bean-hardware` sang TS.
// Field tên giữ nguyên để `From<bean_hardware::…>` máy móc; `Option` = không
// đo được ⇒ UI hiện "—" (K26: không bao giờ 0 giả).
// ---------------------------------------------------------------------------

/// Load average 1/5/15 phút (`/proc/loadavg`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwLoadAverageDto {
    pub one: f64,
    pub five: f64,
    pub fifteen: f64,
}

/// Nhóm CPU.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwCpuDto {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub load_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub per_core_pct: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub load_avg: Option<HwLoadAverageDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub temp_c: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub freq_mhz: Option<f64>,
}

/// Nhóm RAM/swap.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwMemoryDto {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub total_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub available_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub used_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub swap_total_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub swap_used_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub swap_used_pct: Option<f64>,
}

/// Dung lượng + tốc độ I/O một mount.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwDiskMountDto {
    pub mount: String,
    pub device: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fs_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub total_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub used_kb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub used_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub read_bps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub write_bps: Option<f64>,
}

/// Sức khoẻ một ổ S.M.A.R.T. (serial rút gọn 4 ký tự cuối).
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwSmartDiskDto {
    pub device: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub serial_short: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub passed: Option<bool>,
}

/// Nhóm S.M.A.R.T.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwSmartStatusDto {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    pub disks: Vec<HwSmartDiskDto>,
}

/// Nhóm đĩa.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwDisksDto {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    pub mounts: Vec<HwDiskMountDto>,
    pub smart: HwSmartStatusDto,
}

/// Bộ đếm một interface mạng.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwNetIfaceDto {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rx_total_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tx_total_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rx_bps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tx_bps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rx_errors: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tx_errors: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rx_dropped: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tx_dropped: Option<u64>,
}

/// Nhóm mạng.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwNetworkDto {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    pub interfaces: Vec<HwNetIfaceDto>,
}

/// Một GPU.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwGpuInfoDto {
    pub index: u32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub temp_c: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub util_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mem_used_mb: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mem_total_mb: Option<f64>,
}

/// Nhóm GPU.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwGpuDto {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    pub gpus: Vec<HwGpuInfoDto>,
}

/// Một nguồn/pin.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwPowerSourceDto {
    pub name: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub capacity_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub online: Option<bool>,
}

/// Nhóm nguồn/pin.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwPowerDto {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    pub sources: Vec<HwPowerSourceDto>,
}

/// Trạng thái một dịch vụ systemd.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwServiceStateDto {
    pub name: String,
    pub unit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub active: Option<bool>,
}

/// Nhóm dịch vụ.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwServicesDto {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    pub services: Vec<HwServiceStateDto>,
}

/// Snapshot phần cứng một mẫu đo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwSnapshotDto {
    pub taken_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hostname: Option<String>,
    pub cpu: HwCpuDto,
    pub memory: HwMemoryDto,
    pub disks: HwDisksDto,
    pub network: HwNetworkDto,
    pub gpu: HwGpuDto,
    pub power: HwPowerDto,
    pub services: HwServicesDto,
}

/// `GET /api/hardware` — snapshot mới nhất + rule đang firing.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HardwareSnapshotResponse {
    pub snapshot: HwSnapshotDto,
    /// Rule đang firing (`rule_key`), mảng rỗng khi không có.
    pub firing: Vec<String>,
    /// Chu kỳ lấy mẫu (giây) — UI dùng cho refetchInterval.
    pub sample_interval_seconds: u32,
}

/// Một điểm chuỗi số liệu (đã downsample).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct HwSeriesPointDto {
    /// Thời điểm RFC3339 UTC.
    pub t: String,
    /// Giá trị — unavailable đã bị lọc, không có điểm 0 giả.
    pub v: f64,
}

/// `GET /api/hardware/history` — chuỗi một metric.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HardwareHistoryResponse {
    /// Metric theo tên query param.
    pub metric: String,
    /// `scope` (mount/interface/service) khi metric cần.
    pub scope: Option<String>,
    pub points: Vec<HwSeriesPointDto>,
}

/// Một sự kiện cảnh báo.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HwAlertEventDto {
    pub id: i64,
    /// `metric:scope:op`.
    pub rule_key: String,
    /// `firing` | `resolved` | `data_lost`.
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub value: Option<f64>,
    /// `low` | `medium` | `high`.
    pub severity: String,
    pub message: String,
    /// RFC3339 UTC.
    pub at: String,
}

/// `GET /api/hardware/alerts` — sự kiện gần đây + rule đang firing.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct HardwareAlertsResponse {
    pub firing: Vec<String>,
    pub events: Vec<HwAlertEventDto>,
}

// ---------------------------------------------------------------------------
// M39 — chuyển đổi bean-hardware → DTO (field tên giữ nguyên, máy móc).
// ---------------------------------------------------------------------------

impl From<bean_hardware::types::HwSnapshot> for HwSnapshotDto {
    fn from(value: bean_hardware::types::HwSnapshot) -> Self {
        Self {
            taken_at: value.taken_at,
            hostname: value.hostname,
            cpu: value.cpu.into(),
            memory: value.memory.into(),
            disks: value.disks.into(),
            network: value.network.into(),
            gpu: value.gpu.into(),
            power: value.power.into(),
            services: value.services.into(),
        }
    }
}

impl From<bean_hardware::types::CpuStatus> for HwCpuDto {
    fn from(value: bean_hardware::types::CpuStatus) -> Self {
        Self {
            available: value.available,
            reason: value.reason,
            load_pct: value.load_pct,
            per_core_pct: value.per_core_pct,
            load_avg: value.load_avg.map(Into::into),
            temp_c: value.temp_c,
            freq_mhz: value.freq_mhz,
        }
    }
}

impl From<bean_hardware::types::LoadAverage> for HwLoadAverageDto {
    fn from(value: bean_hardware::types::LoadAverage) -> Self {
        Self {
            one: value.one,
            five: value.five,
            fifteen: value.fifteen,
        }
    }
}

impl From<bean_hardware::types::MemoryStatus> for HwMemoryDto {
    fn from(value: bean_hardware::types::MemoryStatus) -> Self {
        Self {
            available: value.available,
            reason: value.reason,
            total_kb: value.total_kb,
            available_kb: value.available_kb,
            used_pct: value.used_pct,
            swap_total_kb: value.swap_total_kb,
            swap_used_kb: value.swap_used_kb,
            swap_used_pct: value.swap_used_pct,
        }
    }
}

impl From<bean_hardware::types::DiskStatus> for HwDisksDto {
    fn from(value: bean_hardware::types::DiskStatus) -> Self {
        Self {
            available: value.available,
            reason: value.reason,
            mounts: value.mounts.into_iter().map(Into::into).collect(),
            smart: value.smart.into(),
        }
    }
}

impl From<bean_hardware::types::DiskMount> for HwDiskMountDto {
    fn from(value: bean_hardware::types::DiskMount) -> Self {
        Self {
            mount: value.mount,
            device: value.device,
            fs_type: value.fs_type,
            total_kb: value.total_kb,
            used_kb: value.used_kb,
            used_pct: value.used_pct,
            read_bps: value.read_bps,
            write_bps: value.write_bps,
        }
    }
}

impl From<bean_hardware::types::SmartStatus> for HwSmartStatusDto {
    fn from(value: bean_hardware::types::SmartStatus) -> Self {
        Self {
            available: value.available,
            reason: value.reason,
            disks: value.disks.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<bean_hardware::types::SmartDisk> for HwSmartDiskDto {
    fn from(value: bean_hardware::types::SmartDisk) -> Self {
        Self {
            device: value.device,
            model: value.model,
            serial_short: value.serial_short,
            passed: value.passed,
        }
    }
}

impl From<bean_hardware::types::NetworkStatus> for HwNetworkDto {
    fn from(value: bean_hardware::types::NetworkStatus) -> Self {
        Self {
            available: value.available,
            reason: value.reason,
            interfaces: value.interfaces.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<bean_hardware::types::NetIface> for HwNetIfaceDto {
    fn from(value: bean_hardware::types::NetIface) -> Self {
        Self {
            name: value.name,
            rx_total_bytes: value.rx_total_bytes,
            tx_total_bytes: value.tx_total_bytes,
            rx_bps: value.rx_bps,
            tx_bps: value.tx_bps,
            rx_errors: value.rx_errors,
            tx_errors: value.tx_errors,
            rx_dropped: value.rx_dropped,
            tx_dropped: value.tx_dropped,
        }
    }
}

impl From<bean_hardware::types::GpuStatus> for HwGpuDto {
    fn from(value: bean_hardware::types::GpuStatus) -> Self {
        Self {
            available: value.available,
            reason: value.reason,
            gpus: value.gpus.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<bean_hardware::types::GpuInfo> for HwGpuInfoDto {
    fn from(value: bean_hardware::types::GpuInfo) -> Self {
        Self {
            index: value.index,
            name: value.name,
            temp_c: value.temp_c,
            util_pct: value.util_pct,
            mem_used_mb: value.mem_used_mb,
            mem_total_mb: value.mem_total_mb,
        }
    }
}

impl From<bean_hardware::types::PowerStatus> for HwPowerDto {
    fn from(value: bean_hardware::types::PowerStatus) -> Self {
        Self {
            available: value.available,
            reason: value.reason,
            sources: value.sources.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<bean_hardware::types::PowerSource> for HwPowerSourceDto {
    fn from(value: bean_hardware::types::PowerSource) -> Self {
        Self {
            name: value.name,
            kind: value.kind,
            capacity_pct: value.capacity_pct,
            status: value.status,
            online: value.online,
        }
    }
}

impl From<bean_hardware::types::ServicesStatus> for HwServicesDto {
    fn from(value: bean_hardware::types::ServicesStatus) -> Self {
        Self {
            available: value.available,
            reason: value.reason,
            services: value.services.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<bean_hardware::types::ServiceState> for HwServiceStateDto {
    fn from(value: bean_hardware::types::ServiceState) -> Self {
        Self {
            name: value.name,
            unit: value.unit,
            state: value.state,
            active: value.active,
        }
    }
}

impl From<bean_hardware::store::AlertEventRow> for HwAlertEventDto {
    fn from(value: bean_hardware::store::AlertEventRow) -> Self {
        Self {
            id: value.id,
            rule_key: value.rule_key,
            state: value.state,
            value: value.value,
            severity: value.severity,
            message: value.message,
            at: value.at,
        }
    }
}

// ---------------------------------------------------------------------------
// M41 — Sổ kế toán (D38): REST mirror các kiểu của `bean-memory` sang TS.
// Tiền tệ: `*_minor` là số nguyên ở đơn vị nhỏ nhất (VND → đồng, USD → cent);
// `*_base_minor` luôn VND (tiền chức năng); `rate_scaled` = tỷ giá × 10⁴.
// Agent chỉ tạo được `draft` — `approve` chỉ qua REST admin + step-up (D38.3).
// ---------------------------------------------------------------------------

/// Một tài khoản trong danh mục kế toán.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceAccountDto {
    /// Số hiệu TK (`111`, `131`…).
    pub code: String,
    pub name: String,
    /// `asset` | `liability` | `equity` | `revenue` | `expense`.
    pub kind: String,
    /// TK cấp trên; rỗng = cấp 1.
    pub parent_code: String,
    /// Map sang chart IFRS; rỗng = chưa map.
    pub ifrs_map: String,
    /// Tắt = không nhận bút toán mới (không có đường xoá).
    pub active: bool,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// `GET /api/finance/accounts` — danh mục, sort theo mã.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceAccountsListResponse {
    pub accounts: Vec<FinanceAccountDto>,
}

/// `PUT /api/finance/accounts` — thêm/sửa một tài khoản (UPSERT theo mã).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceAccountUpsertRequest {
    /// Số hiệu TK, 2–6 chữ số.
    pub code: String,
    /// Tên tài khoản, 1..=200 ký tự.
    pub name: String,
    /// `asset` | `liability` | `equity` | `revenue` | `expense`.
    pub kind: String,
    /// TK cấp trên; rỗng = cấp 1.
    #[serde(default)]
    pub parent_code: String,
    /// Map sang chart IFRS; rỗng = chưa map.
    #[serde(default)]
    pub ifrs_map: String,
}

/// `PUT /api/finance/accounts/{code}/active` — bật/tắt nhận bút toán của TK.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceAccountActiveRequest {
    pub active: bool,
}

/// Kết quả bật/tắt tài khoản.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct FinanceAccountActiveResponse {
    /// `false` khi mã không tồn tại.
    pub updated: bool,
}

/// Một dòng bút toán đã lưu.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceEntryLineDto {
    pub id: i64,
    pub entry_id: i64,
    pub account_code: String,
    /// Tiền gốc của dòng (`VND` | `USD`).
    pub currency: String,
    /// Luôn dương ở đơn vị nhỏ nhất của `currency`.
    pub amount_minor: i64,
    /// `debit` (Nợ) | `credit` (Có).
    pub side: String,
    /// Tỷ giá đã áp lúc tạo (× 10⁴); VND là 10_000.
    pub rate_scaled: i64,
    /// Quy VND lưu cứng — bất biến với mọi thay đổi tỷ giá sau này.
    pub amount_base_minor: i64,
}

/// Một bút toán kèm đầy đủ các dòng.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceEntryDto {
    pub id: i64,
    /// Ngày chứng từ `YYYY-MM-DD`.
    pub entry_date: String,
    /// Kỳ `YYYY-MM` (suy từ ngày).
    pub period: String,
    pub description: String,
    /// `draft` | `posted`.
    pub status: String,
    /// `agent:s<id>` | `ui:<user>` | nguồn cron.
    pub created_by: String,
    /// Rỗng khi còn nháp.
    pub approved_by: String,
    /// RFC3339 UTC; rỗng khi còn nháp.
    pub approved_at: String,
    pub source: String,
    /// RFC3339 UTC.
    pub created_at: String,
    pub lines: Vec<FinanceEntryLineDto>,
}

/// `GET /api/finance/entries?status=&limit=` — sổ nhật ký, mới nhất trước.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceEntriesListResponse {
    pub entries: Vec<FinanceEntryDto>,
}

/// Query của `GET /api/finance/entries`.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct FinanceEntriesQuery {
    /// Lọc trạng thái: `draft` | `posted`; bỏ trống = tất cả.
    #[serde(default)]
    #[ts(optional)]
    pub status: Option<String>,
    /// Số bút toán tối đa (1..=500, mặc định 100).
    #[serde(default)]
    #[ts(optional)]
    pub limit: Option<u32>,
}

/// Dòng bút toán đầu vào khi tạo nháp từ UI.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceEntryLineRequest {
    pub account_code: String,
    /// `VND` | `USD`.
    pub currency: String,
    /// Luôn dương; bên Nợ/Có do `side` quyết định.
    pub amount_minor: i64,
    /// `debit` | `credit`.
    pub side: String,
}

/// `POST /api/finance/entries` — tạo bút toán NHÁP (chưa vào sổ cái). Bất biến
/// cân Nợ/Có kiểm ở tầng store theo `amount_base_minor` (D38.4) — người dùng
/// phải ghi tỷ giá ngày chứng từ trước khi nhập dòng ngoại tệ.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceEntryDraftRequest {
    /// Ngày chứng từ `YYYY-MM-DD` — kỳ suy từ đây.
    pub entry_date: String,
    /// Diễn giải, 1..=500 ký tự.
    pub description: String,
    /// Ít nhất 2 dòng; tổng Nợ = tổng Có theo quy VND.
    pub lines: Vec<FinanceEntryLineRequest>,
}

/// `POST /api/finance/entries/{id}/approve` \| `reject` — step-up mật khẩu (D38.3:
/// con đường duy nhất draft → posted; posted không thể reject, sai thì bút toán đảo).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceEntryDecisionRequest {
    /// Mật khẩu hiện tại để xác minh step-up (D19.5).
    pub password: String,
}

/// Kết quả duyệt/bỏ một bút toán.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceEntryDecisionResponse {
    /// `false` khi id không tồn tại hoặc đã posted (với reject).
    pub updated: bool,
    /// Trạng thái sau quyết định; rỗng khi không đổi được.
    pub status: String,
}

/// Một hóa đơn đầu vào (mua) / đầu ra (bán) — chứng từ lưu sổ, không phát hành (D38.8).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceInvoiceDto {
    pub id: i64,
    /// `buy` = đầu vào, `sell` = đầu ra.
    pub kind: String,
    /// Ký hiệu hóa đơn (NĐ 123/2020).
    pub symbol: String,
    /// Số hóa đơn.
    pub number: String,
    /// MST đối tác (10 hoặc 13 số).
    pub partner_tax_id: String,
    pub partner_name: String,
    /// Ngày phát hành `YYYY-MM-DD`.
    pub issue_date: String,
    pub currency: String,
    /// Tiền trước thuế (minor units, ≥ 0).
    pub net_minor: i64,
    /// Mức thuế GTGT: 0/5/8/10 (%).
    pub vat_rate_pct: i32,
    /// Thuế GTGT (store tự tính từ mức thuế, D38.4).
    pub vat_minor: i64,
    /// Tổng số đã in trên hóa đơn — store kiểm `total == net + vat`.
    pub total_minor: i64,
    /// Hạn thanh toán; rỗng = không ghi.
    pub due_date: String,
    /// `unpaid` | `paid` | `void`.
    pub status: String,
    pub description: String,
    pub created_by: String,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// Tham số `GET /api/finance/invoices?limit=`.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct FinanceInvoicesQuery {
    /// Số hóa đơn tối đa (1..=500, mặc định 100).
    #[serde(default)]
    #[ts(optional)]
    pub limit: Option<u32>,
}

/// `GET /api/finance/invoices?limit=` — sổ hóa đơn, mới nhất trước.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceInvoicesListResponse {
    pub invoices: Vec<FinanceInvoiceDto>,
}

/// `POST /api/finance/invoices` — nhập một hóa đơn. Trùng (kind, symbol, number)
/// bị từ chối; Bean không phát hành hóa đơn điện tử (D38.8).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceInvoiceCreateRequest {
    /// `buy` (đầu vào) | `sell` (đầu ra).
    pub kind: String,
    /// Ký hiệu hóa đơn, 1..=20 ký tự.
    pub symbol: String,
    /// Số hóa đơn, 1..=20 ký tự.
    pub number: String,
    /// MST đối tác (10 hoặc 13 số).
    pub partner_tax_id: String,
    /// Tên đối tác, 1..=200 ký tự.
    pub partner_name: String,
    /// Ngày phát hành `YYYY-MM-DD`.
    pub issue_date: String,
    /// `VND` | `USD`.
    pub currency: String,
    /// Tiền trước thuế (minor units, ≥ 0).
    pub net_minor: i64,
    /// Mức thuế GTGT: 0/5/8/10.
    pub vat_rate_pct: i32,
    /// Tổng số đã in trên hóa đơn — phải đúng `net + vat`, không tự tính thay.
    pub total_minor: i64,
    /// Hạn thanh toán `YYYY-MM-DD`; rỗng = không ghi.
    #[serde(default)]
    pub due_date: String,
    /// Diễn giải, tối đa 500 ký tự.
    #[serde(default)]
    pub description: String,
}

/// `PATCH /api/finance/invoices/{id}` — đổi trạng thái thanh toán.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceInvoiceStatusRequest {
    /// `unpaid` | `paid` | `void` (huỷ phải dùng hóa đơn thay thế, bản gốc giữ).
    pub status: String,
}

/// Kết quả đổi trạng thái hóa đơn.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct FinanceInvoiceStatusResponse {
    /// `false` khi id không tồn tại.
    pub updated: bool,
}

/// Một dòng cân đối số phát sinh (chỉ bút toán đã đăng).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceReportRowDto {
    pub account_code: String,
    pub account_name: String,
    /// `asset` | `liability` | `equity` | `revenue` | `expense`.
    pub kind: String,
    /// Tổng Nợ quy VND trong kỳ.
    pub debit_base_minor: i64,
    /// Tổng Có quy VND trong kỳ.
    pub credit_base_minor: i64,
}

/// Lãi/lỗ một kỳ (doanh thu − chi phí, quy VND).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinancePnlDto {
    pub period: String,
    pub revenue_base_minor: i64,
    pub expense_base_minor: i64,
    pub profit_base_minor: i64,
}

/// Ngân sách một kỳ so với thực tế đã đăng.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceBudgetVsActualDto {
    pub period: String,
    pub account_code: String,
    pub account_name: String,
    /// Hạn mức (minor units VND).
    pub budget_base_minor: i64,
    /// Thực tế đã đăng (chi phí: tổng Nợ; doanh thu: tổng Có).
    pub actual_base_minor: i64,
}

/// Một khoản công nợ chưa thanh toán (hardening M41, D38.9) — một hóa đơn unpaid.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceAgingItemDto {
    pub invoice_id: i64,
    /// `ar` (phải thu — hóa đơn bán) | `ap` (phải trả — hóa đơn mua).
    pub side: String,
    pub partner_name: String,
    pub symbol: String,
    pub number: String,
    /// `YYYY-MM-DD`.
    pub issue_date: String,
    /// `YYYY-MM-DD`; rỗng = không ghi hạn trên chứng từ (nhóm `no_due`).
    pub due_date: String,
    pub currency: String,
    pub total_minor: i64,
    /// Số ngày quá hạn tính tới mốc; `null` = chưa đến hạn hoặc không có hạn.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub days_overdue: Option<i64>,
    /// `not_due` | `d1_30` | `d31_60` | `d61_90` | `d90p` | `no_due`.
    pub bucket: String,
    /// Quy VND theo tỷ giá ngày phát sinh; `null` = thiếu tỷ giá — không bịa.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub total_base_minor: Option<i64>,
}

/// Tổng một phía (AR hoặc AP) theo một đồng tiền.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceAgingTotalsDto {
    pub side: String,
    pub currency: String,
    pub count: u32,
    pub total_minor: i64,
    /// Tổng phần quy được sang VND (các khoản thiếu tỷ giá không nằm trong đây).
    pub total_base_minor: i64,
}

/// `GET /api/finance/aging` — công nợ phải thu/phải trả tại một mốc. Chỉ tính
/// hóa đơn unpaid (paid/void không vào); không lưu DB, tính lại mỗi lần gọi.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceAgingResponse {
    /// Mốc tính, `YYYY-MM-DD`.
    pub as_of: String,
    /// Hóa đơn unpaid, cũ nhất trước (theo hạn, không hạn xếp sau).
    pub items: Vec<FinanceAgingItemDto>,
    pub totals: Vec<FinanceAgingTotalsDto>,
    /// Mô tả các khoản không quy được sang VND vì thiếu tỷ giá ngày phát sinh.
    pub missing_fx: Vec<String>,
}

/// `GET /api/finance/reports/{kind}?period=` — kind: `trial_balance` | `pnl` |
/// `budget`. Mỗi kind chỉ điền đúng phần của nó; các phần khác rỗng.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceReportResponse {
    pub kind: String,
    pub period: String,
    /// Chỉ `trial_balance`.
    pub rows: Vec<FinanceReportRowDto>,
    /// Chỉ `pnl`.
    pub pnl: Option<FinancePnlDto>,
    /// Chỉ `budget`.
    pub budget: Vec<FinanceBudgetVsActualDto>,
}

/// Query của `GET /api/finance/reports/{kind}`.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct FinanceReportQuery {
    /// Kỳ báo cáo `YYYY-MM`.
    pub period: String,
}

/// `PUT /api/finance/budgets` — ghi hạn mức ngân sách một kỳ/tài khoản (UPSERT).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceBudgetPutRequest {
    /// Kỳ `YYYY-MM`.
    pub period: String,
    pub account_code: String,
    /// Hạn mức (minor units VND, ≥ 0).
    pub amount_base_minor: i64,
}

/// Kết quả ghi hạn mức.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct FinanceBudgetPutResponse {
    pub ok: bool,
}

/// Một tỷ giá đã ghi (D38.2): số VND cho 1 đơn vị `currency`, đã nhân 10⁴
/// (26.000 VND/USD → 260_000_000).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceFxRateDto {
    /// `USD` — tỷ giá của tiền chức năng VND là vô nghĩa, bị từ chối.
    pub currency: String,
    /// Ngày chứng từ `YYYY-MM-DD` — tỷ giá áp theo ngày.
    pub rate_date: String,
    pub rate_scaled: i64,
    /// RFC3339 UTC.
    pub created_at: String,
}

/// `GET /api/finance/fx?currency=&date=` — tra tỷ giá một ngày (tự hoán ngày gần nhất).
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinanceFxRateResponse {
    /// `None` khi chưa ghi tỷ giá nào cho ngày đó — bút toán ngoại tệ sẽ bị từ chối.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rate: Option<FinanceFxRateDto>,
}

/// Query của `GET /api/finance/fx`.
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct FinanceFxRateQuery {
    /// Mã tiền tệ (`USD`); `VND` trả 10_000 (1.0).
    pub currency: String,
    /// Ngày `YYYY-MM-DD`.
    pub date: String,
}

/// `PUT /api/finance/fx` — ghi tỷ giá một ngày (UPSERT, admin).
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FinanceFxRatePutRequest {
    /// Mã tiền tệ, phải khác `VND`.
    pub currency: String,
    /// Ngày chứng từ `YYYY-MM-DD`.
    pub rate_date: String,
    /// Tỷ giá × 10⁴ (26.000 VND/USD → 260_000_000), > 0.
    pub rate_scaled: i64,
}

/// Kết quả ghi tỷ giá.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct FinanceFxRatePutResponse {
    pub ok: bool,
}

/// Một kỳ kế toán.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinancePeriodDto {
    /// `YYYY-MM`.
    pub period: String,
    /// `open` | `closed`.
    pub status: String,
}

/// `GET /api/finance/periods` — danh sách kỳ, tăng dần.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct FinancePeriodsListResponse {
    pub periods: Vec<FinancePeriodDto>,
}

/// Kết quả chốt kỳ.
#[derive(Debug, Clone, Copy, Serialize, TS)]
#[ts(export)]
pub struct FinancePeriodCloseResponse {
    /// `false` khi kỳ không tồn tại hoặc đã chốt.
    pub closed: bool,
}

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
