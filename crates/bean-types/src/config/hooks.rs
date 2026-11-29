//! Section `[[hooks]]` — hook pre/post tool use chạy trên host.
//!
//! Hook là **lệnh do người dùng viết trong `bean.toml`** nên được tin cậy ngang cấu
//! hình: tự chạy không qua confirm kể cả với tool `Safe`, nhưng đổi lại mọi lần chạy
//! đều được ghi audit và dữ liệu call chỉ được truyền qua **stdin JSON** — không bao
//! giờ qua argv — để lệnh không thể bị tiêm tham số từ nội dung không tin cậy.
//!
//! Vì chạy trên host, hook **không** nằm trong bảng `SETTINGS` đại diện được array-
//! of-tables (giống `[[mcp_servers]]`): đổi cấu hình hooks cần restart để có hiệu lực.

use serde::{Deserialize, Serialize};

/// Phase mà hook gắn vào — một mảng `[[hooks]]` duy nhất, phân biệt bằng trường này.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HookPhase {
    /// Chạy **trước** tool. Thoát mã `2` ⇒ chặn tool call; mã khác 0/`1` chỉ là cảnh
    /// báo, tool vẫn chạy (fail-open — hook không được phép biến lỗi infra thành block).
    Pre,
    /// Chạy **sau** tool (kể cả tool lỗi/hết thời gian; bỏ qua khi lượt bị huỷ).
    /// Stdout được nối vào tool result với nhãn `[hook]`.
    Post,
}

/// Timeout mặc định của một lần chạy hook (giây).
pub const DEFAULT_HOOK_TIMEOUT_SECONDS: u32 = 10;

/// Trần timeout (giây). Hook chạy trên host và chạy **nội tuyến** trong `run_tool_call`,
/// nên chờ quá lâu là giữ slot của cả lượt — 60 giây là đủ dài cho lint/format check.
pub const MAX_HOOK_TIMEOUT_SECONDS: u32 = 60;

fn default_hook_timeout() -> u32 {
    DEFAULT_HOOK_TIMEOUT_SECONDS
}

/// Một mục `[[hooks]]`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HookEntry {
    /// `pre` (trước tool, có thể chặn) hoặc `post` (sau tool, bổ sung thông tin).
    pub phase: HookPhase,
    /// Regex khớp **tên tool**; rỗng ⇒ khớp mọi tool. Regex lỗi biên dịch bị bỏ qua
    /// lúc runtime (warn + skip, kiểu skills loader) — không phá khởi động.
    #[serde(default)]
    pub matcher: String,
    /// Lệnh chạy trên host: `sh -c` (Unix) / `cmd /C` (Windows), cwd = workspace root
    /// của project, môi trường kế thừa tiến trình Bean.
    ///
    /// **Cảnh báo injection:** dữ liệu call (tên tool, args JSON) chỉ đi qua stdin —
    /// đừng bao giờ nối chuỗi args/đường dẫn vào `command`.
    pub command: String,
    /// Timeout (giây), mặc định [`DEFAULT_HOOK_TIMEOUT_SECONDS`], trần
    /// [`MAX_HOOK_TIMEOUT_SECONDS`]; validate chặn ngoài khoảng.
    #[serde(default = "default_hook_timeout")]
    pub timeout_seconds: u32,
}
