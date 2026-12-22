use serde::{Deserialize, Serialize};
use ts_rs::TS;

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
