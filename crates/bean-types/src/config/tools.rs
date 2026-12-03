//! Section `[tools]`, `[security.sandbox]`, `[security]`.

use serde::{Deserialize, Serialize};

use super::*;

/// `[tools]`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ToolsConfig {
    /// Nhóm tool bật lên (xem [`KNOWN_TOOL_GROUPS`]).
    pub enabled: Vec<String>,
    /// Cấu hình riêng cho `web_search`.
    pub web_search: WebSearchConfig,
}

impl Default for ToolsConfig {
    fn default() -> Self {
        Self {
            enabled: KNOWN_TOOL_GROUPS.iter().map(|s| (*s).to_string()).collect(),
            web_search: WebSearchConfig::default(),
        }
    }
}

/// `[security.sandbox]`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct SandboxConfig {
    /// `docker` (mặc định) hoặc `host`.
    pub mode: SandboxMode,
    /// Image sandbox (Debian slim, **không** kèm Node — agents.md mục 15.2).
    pub image: String,
    /// Cho container ra mạng hay không (mặc định: không).
    pub network: bool,
    /// Trần bộ nhớ (`docker --memory`).
    pub memory: String,
    /// Số CPU được dùng.
    pub cpus: f32,
    /// Trần số tiến trình trong container (`docker --pids-limit`, chống fork bomb).
    pub pids_limit: u32,
    /// Thời gian tối đa cho một lệnh shell (giây).
    pub timeout_seconds: u64,
    /// Whitelist tên chương trình cho **host mode** (Q8): lệnh mà chữ đầu khớp
    /// một tên trong danh sách và **không** chứa ký tự nối shell (`; & | > < \`
    /// `$ ( )` xuống dòng, `\`) chạy thẳng không hỏi (`Safe`); lệnh còn lại giữ
    /// `Dangerous` như cũ. Rỗng (mặc định) ⇒ whitelist tắt, host mode hỏi mọi lệnh
    /// (fail-closed). **Không** đưa interpreter (`sh`, `bash`, `python`, `perl`…)
    /// vào danh sách — cờ `-c`/`-e` của chúng chạy code bất kỳ mà không cần ký tự nối.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub host_allow_programs: Vec<String>,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            mode: SandboxMode::Docker,
            image: "Bean-sandbox:latest".to_string(),
            network: false,
            memory: "512m".to_string(),
            cpus: 1.0,
            pids_limit: 64,
            timeout_seconds: 60,
            host_allow_programs: Vec::new(),
        }
    }
}

/// `[security.checkpoint]` (D26) — snapshot workspace cho mỗi lượt.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct CheckpointConfig {
    /// Bật chụp checkpoint trước tool đầu tiên có mức rủi ro cao hơn `Safe`.
    /// Tắt thì tool `rollback_workspace` không được đăng ký.
    pub enabled: bool,
    /// Số checkpoint gần nhất giữ lại; cũ hơn bị xoá khi chụp mới.
    pub keep: u32,
    /// Trần tổng dung lượng workspace (MB) để chụp; vượt thì bỏ qua lượt đó
    /// và tool ghi bị từ chối với thông báo rõ ràng (an toàn trước tiện nghi).
    pub max_workspace_mb: u64,
}

impl Default for CheckpointConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            keep: 10,
            max_workspace_mb: 200,
        }
    }
}

/// `[security]`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct SecurityConfig {
    /// Ngân sách token mỗi ngày (mục 15.9).
    pub daily_token_budget: u64,
    /// Trần thời gian cho mỗi tool call (giây, agents.md mục 6).
    pub tool_timeout_seconds: u64,
    /// Thời gian chờ người dùng duyệt một confirm (giây) — hết giờ coi như DENY
    /// (agents.md mục 10, mặc định 300). Tăng lên khi người dùng thường xuyên
    /// rời máy giữa chừng (web push/notification D32 cần thời gian đến máy).
    pub confirm_timeout_seconds: u64,
    /// Cấu hình sandbox cho `run_shell`.
    pub sandbox: SandboxConfig,
    /// Checkpoint workspace (D26).
    pub checkpoint: CheckpointConfig,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            daily_token_budget: 2_000_000,
            tool_timeout_seconds: 60,
            confirm_timeout_seconds: 300,
            sandbox: SandboxConfig::default(),
            checkpoint: CheckpointConfig::default(),
        }
    }
}
