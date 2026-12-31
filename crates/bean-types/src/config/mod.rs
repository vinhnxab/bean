//! Cấu hình `bean.toml` (agents.md mục 18).
//!
//! Nguyên tắc:
//! * **Không bao giờ** chứa secret trong file cấu hình — chỉ tên biến môi trường (`*_env`).
//!   Giá trị thật lấy qua [`Config::resolve_secrets_with`] và bọc `secrecy::SecretString`.
//! * `#[serde(deny_unknown_fields)]`: gõ sai khoá là lỗi ngay, không im lặng bỏ qua.
//! * Mọi trường đều có giá trị mặc định để `chat` chạy được khi chưa có `bean.toml`
//!   (xem `docs/decisions.md` D5.11), nhưng `validate()` vẫn bắt các tổ hợp vô nghĩa.
//! ## Bản đồ module
//!
//! ```text
//! config/
//! ├─ mod.rs                   Config, ResolvedSecrets, hằng số, re-export
//! ├─ error.rs                 ConfigError, expand_tilde
//! ├─ enums.rs                 enum dùng chung
//! ├─ agent.rs                 [agent] [roles] [projects] [data]
//! ├─ llm.rs                   [llm] [tools.web_search] [learning]
//! ├─ tools.rs                 [tools] [security.sandbox] [security]
//! ├─ channels.rs              [web] [telegram]
//! ├─ integrations.rs          [[mcp_servers]] [mcp] [browser]
//! ├─ hooks.rs                 [[hooks]] hook pre/post tool use
//! ├─ products.rs              [billing] [scan] [marketing] [qa]
//! ├─ voice.rs                 [voice] push-to-talk (M27)
//! ├─ load.rs                  load / load_or_default / validate
//! ├─ access.rs                accessor rbac / role / mcp / project
//! ├─ validate.rs              validate lõi
//! ├─ validate_integrations.rs validate tích hợp
//! ├─ validators.rs            validator dùng chung (scope, origin, env, URL)
//! └─ secrets.rs               resolve_* từ biến môi trường
//! ```
//!
//! Test nằm ở `tests/config.rs`.

use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Serde cho trường `api_key: Option<SecretString>` trong cấu hình (K30).
///
/// * Deserialize: nhận chuỗi thô từ TOML/JSON rồi bọc [`SecretString`] ngay tại biên —
///   sau khi nạp, không còn `String` plaintext nào trong `Config`.
/// * Serialization exposes plaintext. UI credentials belong in the secret store.
/// * `Debug` của `SecretString` luôn redact, nên `{:?}`-log `Config` không lộ key.
pub(crate) mod secret_serde {
    use secrecy::{ExposeSecret, SecretString};
    use serde::{Deserialize, Deserializer, Serializer};

    pub(crate) fn serialize<S: Serializer>(
        key: &Option<SecretString>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match key {
            Some(key) => serializer.serialize_some(key.expose_secret()),
            None => serializer.serialize_none(),
        }
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<SecretString>, D::Error> {
        Ok(Option::<String>::deserialize(deserializer)?.map(SecretString::from))
    }
}

mod access;
mod agent;
mod channels;
mod crm;
mod enums;
mod error;
mod finance;
mod hardware;
mod hooks;
mod integrations;
mod llm;
mod llm_state;
mod llm_store;
mod load;
mod products;
mod roles_store;
mod secrets;
mod settings_state;
mod tools;
mod validate;
mod validate_embedding;
mod validate_hardware;
mod validate_integrations;
mod validate_voice;
mod validators;
mod voice;
mod voice_state;

pub use agent::{AgentConfig, AgentLanguage, DataConfig, ProjectConfig, RoleConfig};
pub use channels::{TelegramConfig, WebConfig};
pub use crm::{CrmConfig, CrmRemindersConfig};
pub use enums::{
    LlmProviderKind, QaRunner, SandboxMode, ScanTargetKind, SpeechProviderKind, WebSearchProvider,
};
pub use error::ConfigError;
pub use finance::{FinanceConfig, FinanceRemindersConfig};
pub use hardware::{
    AlertMetric, AlertOp, AlertSeverity, DEFAULT_RETENTION_HOURS, DEFAULT_RULE_FOR_SECONDS,
    DEFAULT_SAMPLE_INTERVAL_SECONDS, HardwareAlertRule, HardwareAlertsConfig, HardwareConfig,
    MAX_RETENTION_HOURS, MAX_SAMPLE_INTERVAL_SECONDS, MIN_RETENTION_HOURS,
    MIN_SAMPLE_INTERVAL_SECONDS,
};
pub use hooks::{DEFAULT_HOOK_TIMEOUT_SECONDS, HookEntry, HookPhase, MAX_HOOK_TIMEOUT_SECONDS};
mod agent_mode;
pub use agent_mode::AgentMode;
pub use integrations::{
    BrowserConfig, CameraFileEntry, LiveConfig, McpClientConfig, McpServerConfig,
    McpServerConfigSettings, StreamerConfig,
};
pub use llm::{
    DEFAULT_EMBEDDING_DIMENSIONS, DEFAULT_PROFILE_NAME, EmbeddingConfig, LearningConfig, LlmConfig,
    LlmProfile, LlmProfileInvalid, WebSearchConfig, default_max_tokens, validate_profile_name,
};
pub use llm_state::{LLM_STATE_FILE, LlmState};
pub use llm_store::{remove_stored_api_keys, write_llm_providers};
pub use products::{
    BillingConfig, MarketingConfig, QaConfig, QaSandboxConfig, QaSuiteConfig, ScanSandboxConfig,
    ScanScopeEntry, SecurityScanConfig,
};
pub use roles_store::{roles_to_array_of_tables, write_roles, write_user_roles};
pub use secrets::SECRETS_FILE;
pub use settings_state::{
    SETTINGS_STATE_FILE, SettingsState, apply_persisted_settings_state, settings_state_path,
    settings_state_path_from_config,
};
pub use tools::{CheckpointConfig, SandboxConfig, SecurityConfig, ToolsConfig};
pub use validators::validate_scope_value;
pub use voice::VoiceConfig;
pub use voice_state::{VOICE_STATE_FILE, VoiceState};

/// Tên file cấu hình mặc định ở gốc workspace.
pub const DEFAULT_CONFIG_FILE: &str = "bean.toml";

/// Định danh `user_id` mặc định của kênh web.
///
/// Khai báo ở `bean-types` (không phải `bean-web`) vì `Config` cần giá trị
/// này làm **mặc định serde** mà không được phụ thuộc vào crate web — hướng phụ thuộc
/// của workspace là `types ← tools ← core ← web`.
pub const DEFAULT_WEB_USER: &str = "web:admin";

/// Tên nhóm tool browser trong `[tools] enabled` (M26).
pub const BROWSER_TOOL_GROUP: &str = "browser";

/// Tên nhóm tool QA trong `[tools] enabled` (M27).
pub const QA_TOOL_GROUP: &str = "qa";

/// Tên nhóm tool streamer trong `[tools] enabled` (M35) — điều khiển dịch vụ
/// relay RTSP→WebRTC; vẫn cần `[streamer].enabled = true` mới đăng ký.
pub const STREAMER_TOOL_GROUP: &str = "streamer";

/// Tên nhóm tool livestream trong `[tools] enabled` (M36).
pub const LIVE_TOOL_GROUP: &str = "live";

/// Tag RBAC của domain giám sát phần cứng (M39) — thấy tool `hardware_status` và
/// REST `/api/hardware*`. Tag riêng, không tái dùng `infra-read`: xem nhiệt độ/đĩa
/// của chính máy là quyền quan sát hẹp hơn (chỉ đọc số liệu phần cứng), tách khỏi
/// quyền xem hạ tầng quét được.
pub const HARDWARE_TAG: &str = "hardware-read";

/// Tên nhóm tool Bean World trong `[tools] enabled` — bảng công việc
/// `Project → Task → Note` dùng chung giữa người thật (UI/REST) và agent
/// (tool `work_*`).
pub const WORK_TOOL_GROUP: &str = "work";

/// Tên nhóm tool git chỉ đọc trong `[tools] enabled` (M45, D42) — `git_status`,
/// `git_diff` luôn Safe; thao tác git ghi vẫn qua nhóm `shell`.
pub const GIT_TOOL_GROUP: &str = "git";

/// Nhóm tool hợp lệ cho `[tools] enabled` (agents.md mục 7.3).
pub const KNOWN_TOOL_GROUPS: &[&str] = &[
    "files",
    GIT_TOOL_GROUP,
    "shell",
    "web",
    "memory",
    "skills",
    "schedule",
    // Nhóm tool browser nội bộ (M26) — nói thẳng CDP, không qua MCP/npm. Vẫn cần
    // `[browser].enabled = true` mới thực sự đăng ký (xem `validate_browser`).
    BROWSER_TOOL_GROUP,
    BILLING_TOOL_GROUP,
    QA_TOOL_GROUP,
    WORK_TOOL_GROUP,
    STREAMER_TOOL_GROUP,
    LIVE_TOOL_GROUP,
    // Nhóm tool kế toán (M41): báo cáo đọc, bút toán/hóa đơn ghi nháp.
    FINANCE_TOOL_GROUP,
    // Nhóm tool pháp lý (M42): tra hạn, kiểm chứng từ đọc; hồ sơ pháp lý ghi nháp.
    LEGAL_TOOL_GROUP,
    // Nhóm tool CRM (D40): danh bạ đọc; tạo contact/log touch/archive ghi.
    CRM_TOOL_GROUP,
];

/// Tên nhóm tool billing trong `[tools] enabled`.
pub const BILLING_TOOL_GROUP: &str = "billing";

/// Tag RBAC của domain tài chính (M22a).
pub const BILLING_TAG: &str = "billing-read";

/// Tag RBAC **đọc** sổ kế toán (M41) — báo cáo, hóa đơn, danh mục.
/// Tách khỏi `billing-read`: cloud cost là số tiền ra khỏi máy, sổ kế toán
/// là dữ liệu pháp lý nội bộ — cấp riêng để có thể cho đọc sổ mà không mở
/// billing và ngược lại.
pub const FINANCE_READ_TAG: &str = "finance-read";

/// Tag RBAC **ghi nháp** sổ kế toán (M41) — tạo bút toán nháp, nhập hóa đơn.
/// KHÔNG bao giờ cho đăng sổ: duyệt là hành động người dùng qua REST step-up
/// (D38.3), không tồn tại tool nào chuyển draft→posted.
pub const FINANCE_WRITE_TAG: &str = "finance-write";

/// Tên nhóm tool kế toán trong `[tools] enabled` (M41).
pub const FINANCE_TOOL_GROUP: &str = "finance";

/// Tag RBAC **đọc** hồ sơ pháp lý (M42) — sổ hồ sơ, hạn kê khai, kết quả kiểm
/// tra chứng từ. Tách khỏi `finance-read`: người pháp lý cần hồ sơ + hạn nhưng
/// không phải thấy số tiền từng bút toán.
pub const LEGAL_READ_TAG: &str = "legal-read";

/// Tag RBAC **ghi nháp** hồ sơ pháp lý (M42) — tạo hồ sơ/điều chỉnh trạng thái
/// vòng đời. KHÔNG bao giờ cho duyệt hồ sơ: duyệt là hành động người dùng qua
/// REST step-up (D39.3), không tồn tại tool nào chuyển draft→active.
pub const LEGAL_DRAFT_TAG: &str = "legal-draft";

/// Tên nhóm tool pháp lý trong `[tools] enabled` (M42).
pub const LEGAL_TOOL_GROUP: &str = "legal";

/// Tag RBAC **đọc** danh bạ CRM (D40) — danh bạ, lịch sử tương tác.
pub const CRM_READ_TAG: &str = "crm-read";

/// Tag RBAC **ghi** CRM (D40) — tạo contact, log touch, archive.
pub const CRM_WRITE_TAG: &str = "crm-write";

/// Tên nhóm tool CRM trong `[tools] enabled` (D40).
pub const CRM_TOOL_GROUP: &str = "crm";

/// Tiền chức năng của sổ (M41, D38.2) — mọi `amount_base_minor` quy về VND.
pub const FINANCE_BASE_CURRENCY: &str = "VND";

/// Các đồng tiền sổ nhận (M41, D38.2): VND (tiền chức năng) + USD.
/// Cặp là hợp đồng của schema: thêm tiền tệ là quyết định thiết kế riêng,
/// không phải tham số cấu hình (một công ty, hai tiền tệ — quyết định 2026-12-17).
pub const FINANCE_CURRENCIES: &[&str] = &["VND", "USD"];

/// Số chữ số thập phân của đơn vị nhỏ nhất theo ISO 4217: VND exponent 0
/// (đồng), USD exponent 2 (cent). UI/REST định dạng tiền từ cặp
/// (amount_minor, exponent) này.
#[must_use]
pub fn finance_minor_exponent(currency: &str) -> Option<u32> {
    match currency {
        "VND" => Some(0),
        "USD" => Some(2),
        _ => None,
    }
}

/// Tỷ giá scale: 1.0000 VND/đơn vị → 10_000. Ví dụ 25.410,1234 VND/USD →
/// 254_101_234. Số nguyên để không mất chính xác qua float.
pub const FINANCE_FX_SCALE: i64 = 10_000;

// Tag RBAC của domain marketing (M24) định nghĩa ở `rbac.rs`; re-export ở đây để các
// tool import cùng chỗ với `INFRA_SCAN_TAG`/`BILLING_TAG`.
pub use crate::rbac::{MARKETING_DRAFT_TAG, MARKETING_PUBLISH_TAG, MARKETING_READ_TAG};

/// Tag RBAC của domain quét bảo mật (M23).
///
/// Cùng giá trị với tag mà `run_shell` mang, để vai trò trực trật bảo mật chạy được cả tool
/// quét lẫn `run_shell` — nguyên lý four-eyes: vai trò này cần cả hai.
pub const INFRA_SCAN_TAG: &str = "infra-scan";

/// Tag kiến trúc **trực trật** (M42) — role mang tag này làm việc **qua người quản
/// trị** trên sơ đồ Dashboard: không do Manager điều phối, mà nằm hàng trực tiếp
/// (viền nét đứt, như bảo mật). Tag thuần kiến trúc, không gắn tool nào — chỉ
/// đổi `relation()`; quyền hành động vẫn hoàn toàn do các tag khác quyết định.
/// Ví dụ: `legal` (pháp lý chuyên trách) — người dùng duyệt mọi hồ sơ, nên agent
/// báo cáo trực tiếp thay vì qua Manager (D39.6).
pub const DIRECT_TO_USER_TAG: &str = "direct-to-user";

/// Tag RBAC chỉ đọc hạ tầng (M22) — đọc log/CVE/uptime qua MCP client.
pub const INFRA_READ_TAG: &str = "infra-read";

/// Tag RBAC của tool `memory_query` (M25) — đọc `MEMORY.md`/`USER.md`, **không** cho sửa.
///
/// Tag riêng, không dùng lại `memory` group: M25 yêu cầu đường MCP server chỉ expose
/// đúng ba tag `infra-read`/`billing-read`/`memory-read`, nên danh tính "đọc bộ nhớ"
/// phải là một tag tường minh chứ không phải "tool không gắn tag" (xem D16.1).
pub const MEMORY_READ_TAG: &str = "memory-read";

/// Tag RBAC cho phép **ghi** code (M21.2) — vai trò `developer`.
///
/// Tách riêng khỏi `infra-scan` để nguyên tắc four-eyes suy ra được: role review
/// (`qa`) giữ `dev-read`/`test-run` nhưng tuyệt đối không có tag này, và
/// `validate_rbac` chặn trường hợp vừa cấp vừa cấm.
pub const DEV_WRITE_TAG: &str = "dev-write";

/// Tag RBAC cho phép **đọc** code để review — không kèm quyền ghi.
pub const DEV_READ_TAG: &str = "dev-read";

/// Tag RBAC cho phép chạy bộ test.
pub const TEST_RUN_TAG: &str = "test-run";

/// Tag RBAC của domain streamer (M35) — thấy/cọp `streamer_status`/`streamer_control`.
///
/// Tag riêng, không dùng lại `infra-read`/`infra-scan`: điều khiển camera relay là
/// quyền hành động trên dịch vụ systemd riêng, không suy ra được từ quyền đọc hạ tầng.
pub const STREAMER_TAG: &str = "streamer-control";

/// Tag RBAC của domain live stream (M36) — thấy/cọp `live_status`/`live_control`.
/// `live_start` là `Dangerous` (phát công khai, không thu hồi), không có "cho phép\n/// trong phiên".
pub const LIVE_TAG: &str = "live-control";

/// Tag RBAC của domain quản lý tên miền (M37.3) — xem/sửa domain, DNS, SSL/TLS.
/// Dùng cho tool quản lý domain nhà cung cấp (Cloudflare, GoDaddy, v.v.).
pub const DOMAIN_TAG: &str = "domain-control";

/// Tag RBAC của domain quản lý hosting/VPS/cloud server (M37.3) — khởi động,
/// dừng, khởi động lại dịch vụ, xem log hệ thống.
pub const HOSTING_TAG: &str = "hosting-control";

/// Tên project mặc định — ánh xạ tới `agent.workspace` (M21.1).
pub const DEFAULT_PROJECT: &str = "default";

/// Trần cho [`McpServerConfig::call_timeout_seconds`] (giây).
///
/// Một giờ là trần có chủ đích: tool chạy lâu thực sự (truy vấn SIEM, xuất báo cáo, quét
/// hạ tầng…) cần hơn 60 giây, nhưng một MCP server treo vô hạn sẽ giữ cả slot của agent
/// loop (`max_steps`) — lỗi thật sự nằm ở chỗ không có trần.
pub const MAX_MCP_CALL_TIMEOUT_SECONDS: u32 = 3600;

/// Tiền tố danh tính của client MCP (M25) — **tách biệt hoàn toàn** khỏi `telegram:`/`web:`.
///
/// `Router::authorize` yêu cầu `user_id` bắt đầu bằng `<channel>:`; MCP client đi qua
/// cổng riêng nên identity này được dựng từ `[[mcp_clients]].name`.
pub const MCP_CLIENT_PREFIX: &str = "mcp-client:";

/// Cấu hình gốc của Bean (`bean.toml`).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// `[agent]`.
    pub agent: AgentConfig,
    /// `[data]`.
    pub data: DataConfig,
    /// `[llm]`.
    pub llm: LlmConfig,
    /// `[embedding]` — vector nhúng cho hybrid search pgvector (M34).
    pub embedding: EmbeddingConfig,
    /// `[tools]`.
    pub tools: ToolsConfig,
    /// `[[roles]]` — bảng role của RBAC (M21.2).
    pub roles: Vec<RoleConfig>,
    /// `[billing]` — domain tài chính read-only (M22a).
    pub billing: BillingConfig,
    /// `[[infra_scope]]` — danh sách target **được phép quét** (M23).
    ///
    /// Rỗng ⇒ mọi lần quét đều bị từ chối (fail-closed). Đây là mặc định an toàn: agent
    /// không thể trở thành công cụ quét bất kỳ host nào khi chưa được khai báo rõ ràng.
    pub infra_scope: Vec<ScanScopeEntry>,
    /// `[security_scan]` — domain quét bảo mật (M23).
    pub security_scan: SecurityScanConfig,
    /// `[browser]` — tool browser nội bộ, nói thẳng CDP (M26).
    pub browser: BrowserConfig,
    /// `[marketing]` — domain marketing (M24).
    pub marketing: MarketingConfig,
    /// `[qa]` — domain chạy test suite cho vai trò `qa` (M27).
    pub qa: QaConfig,
    /// `[streamer]` — điều khiển dịch vụ relay RTSP→WebRTC cho camera (M35).
    pub streamer: StreamerConfig,
    /// `[live]` — ingest live stream từ trình duyệt, đẩy RTMPS lên nền tảng xã hội (M36).
    pub live: LiveConfig,
    /// `[hardware]` — giám sát phần cứng read-only + cảnh báo theo ngưỡng (M39).
    pub hardware: HardwareConfig,
    /// `[finance]` — domain kế toán M41 (hiện chỉ có nhắc hạn công nợ, D38.9).
    pub finance: FinanceConfig,
    /// `[crm]` — domain CRM giai đoạn 1 M43 (hiện chỉ có nhắc follow-up, D40).
    pub crm: CrmConfig,
    /// `[voice]` — push-to-talk trên web (M27).
    pub voice: VoiceConfig,
    /// `[[projects]]` — project profile (M21.1). Rỗng ⇒ chỉ có project `default`
    /// ánh xạ tới `agent.workspace`.
    pub projects: Vec<ProjectConfig>,
    /// `[learning]` — reflection và duyệt skill nháp.
    pub learning: LearningConfig,
    /// `[security]`.
    pub security: SecurityConfig,
    /// `[web]`.
    pub web: WebConfig,
    /// `[telegram]`.
    pub telegram: TelegramConfig,
    /// Cameras served by the separate streamer process.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cameras: Vec<CameraFileEntry>,
    /// `[[mcp_servers]]`.
    pub mcp_servers: Vec<McpServerConfig>,
    /// `[[mcp_clients]]` — client MCP nào được phép gọi vào Bean (M25).
    pub mcp_clients: Vec<McpClientConfig>,
    /// `[mcp_server]` — Bean đóng vai MCP server read-only (M25).
    pub mcp_server: McpServerConfigSettings,
    /// `[[hooks]]` — hook pre/post tool use chạy trên host. Rỗng (mặc định) ⇒ không
    /// sinh tiến trình nào; đổi cấu hình cần restart.
    pub hooks: Vec<HookEntry>,
}

/// Secret đã đọc từ biến môi trường.
///
/// **Không bao giờ** in giá trị: `Debug` chỉ cho biết biến nào đã được đặt (agents.md mục 15.6).
#[derive(Clone)]
pub struct ResolvedSecrets {
    /// API key của LLM provider.
    pub llm_api_key: Option<SecretString>,
    /// API key của `web_search` (bỏ trống khi provider là SearXNG hoặc nhóm `web` bị tắt).
    pub web_search_api_key: Option<SecretString>,
    /// Bot token Telegram (chỉ khi `telegram.enabled = true`).
    pub telegram_token: Option<SecretString>,
}

impl ResolvedSecrets {
    /// Đã có API key cho LLM chưa (dùng để báo lỗi sớm thay vì lộn xộn lúc gọi API).
    #[must_use]
    pub fn has_llm_api_key(&self) -> bool {
        self.llm_api_key.is_some()
    }
}

fn presence(secret: &Option<SecretString>) -> &'static str {
    if secret.is_some() { "<set>" } else { "<unset>" }
}

impl fmt::Debug for ResolvedSecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResolvedSecrets")
            .field("llm_api_key", &presence(&self.llm_api_key))
            .field("web_search_api_key", &presence(&self.web_search_api_key))
            .field("telegram_token", &presence(&self.telegram_token))
            .finish()
    }
}
