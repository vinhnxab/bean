use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::ws::RiskDto;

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
