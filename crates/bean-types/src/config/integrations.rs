//! Section `[[mcp_servers]]`, `[mcp]`, `[browser]`.

use std::collections::BTreeMap;

use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

/// Một mục `[[mcp_servers]]` (agents.md mục 16).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct McpServerConfig {
    /// Tên server, dùng làm tiền tố `mcp__<server>__<tool>`.
    pub name: String,
    /// Lệnh khởi chạy (có thể là `docker run …` để bọc server không tin cậy).
    pub command: String,
    /// Tham số dòng lệnh.
    #[serde(default)]
    pub args: Vec<String>,
    /// Biến môi trường truyền cho tiến trình con.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// `true` ⇒ tool của server hạ xuống `Safe`; mặc định `false` ⇒ `Confirm`.
    #[serde(default)]
    pub trust: bool,
    /// Timeout cho **một lần gọi tool** của server này (giây).
    ///
    /// `None` ⇒ dùng mặc định 60 giây của [`McpTimeouts`](https://docs.rs/bean-tools).
    /// Cần cho tool chạy lâu thực sự (truy vấn SIEM, xuất báo cáo…), vì bị cắt ở 60s sẽ
    /// thành tool error *giả* khiến model tưởng server hỏng rồi thử lại vô ích.
    ///
    /// Giá trị phải nằm trong `1..=`[`MAX_MCP_CALL_TIMEOUT_SECONDS`].
    #[serde(default)]
    pub call_timeout_seconds: Option<u32>,
    /// Biến môi trường của tiến trình Bean được phép **kế thừa** cho server này.
    ///
    /// Mặc định rỗng, và đó là hành vi đúng: `connect_service` dùng `env_clear()` để
    /// server không thấy secret của host (mục 15.6). Nhưng `env_clear()` xoá luôn
    /// `PATH`, nên **MCP server cần `PATH` để chạy sẽ chết ngay** — ví dụ wrapper có
    /// shebang `#!/usr/bin/env <interpreter>`, thiếu `PATH` thì `env` không tìm thấy
    /// trình thông dịch và tiến trình con thoát với status 127.
    ///
    /// Trường này là cách thay đổi *có kiểm soát* thay vì bỏ `env_clear()`: chỉ những
    /// biến được liệt kê mới được truyền, và `env` tường minh luôn thắng.
    #[serde(default)]
    pub inherit_env: Vec<String>,
    /// Tag RBAC mà role phải giữ để thấy/cọp tool của server này (M22).
    ///
    /// Rỗng (mặc định) ⇒ mọi role đã được cấp quyền đều thấy, giữ hành vi cũ. Đặt
    /// `["infra-read"]` cho server SIEM/CVE để chỉ role giám sát mới thấy (xem
    /// `docs/decisions.md` D12.1).
    #[serde(default)]
    pub tool_tags: Vec<String>,
    /// Explicitly allow exposing this MCP server's tools to every role when
    /// `tool_tags` is empty and RBAC is enabled (K39 safeguard).
    ///
    /// Recommended only for strictly read-only servers. Leaving both `tool_tags`
    /// empty and `allow_untagged = false` is rejected when RBAC is enabled.
    #[serde(default)]
    pub allow_untagged: bool,
}

/// Một client MCP được phép gọi vào Bean (M25, `[[mcp_clients]]`).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct McpClientConfig {
    /// Tên client (kebab-case), ví dụ `cline`, `cursor`, `opencode`.
    ///
    /// Danh tính đầy đủ là `mcp-client:<name>` — **tách biệt hoàn toàn** khỏi
    /// `telegram:<id>` / `web:admin` (Plan.md M25 mục 2): token của một client bị lộ
    /// không tự động đổi thành quyền của bạn qua Telegram.
    pub name: String,
    /// Role mà client này dùng; phải có trong `[[roles]]` và trong
    /// `agent.user_roles["mcp-client:<name>"]` (validate kiểm ở tầng code).
    ///
    /// Cấu hình này là **chính sách**, không phải credential: hash token nằm trong
    /// SQLite (`data.dir/bean.db`) nên `bean.toml` — thường được commit —
    /// không bao giờ chứa bí mật (xem `Store::create_mcp_client`).
    pub role: String,
}

/// `[mcp_server]` — Bean đóng vai **MCP server** read-only (M25).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct McpServerConfigSettings {
    /// Bật chế độ MCP server. Mặc định `false` (bề mặt tấn công mới, phải bật tường minh).
    pub enabled: bool,
    /// Bật transport HTTP (streamable-HTTP/SSE). stdio luôn khả dụng qua `bean mcp`.
    pub http_enabled: bool,
    /// Địa chỉ bind cho transport HTTP; mặc định chỉ loopback, giống `[web]` (mục 15.7).
    pub bind: SocketAddr,
    /// Origin công khai của endpoint MCP (kiểm `Host`/`Origin` khi bật HTTP).
    pub public_origin: String,
    /// Cho phép bind ngoài loopback — phải đặt sau reverse proxy TLS/Tailscale.
    pub allow_remote: bool,
    /// TTL của token client (giờ). `0` ⇒ không hết hạn.
    pub token_ttl_hours: u32,
    /// Cho phép truy cập theo `Host` khác `public_origin` (mặc định chỉ loopback).
    pub allowed_hosts: Vec<String>,
    /// Số request/phút tối đa cho **một token** trên transport HTTP (K24).
    ///
    /// Chỉ có tác dụng khi `http_enabled = true`. `0` = không giới hạn. Mặc định 120
    /// đủ rộng cho một phiên coding dài (agent gọi tool liên tục) nhưng vẫn chặn được
    /// token lộ bị dùng để quét dữ liệu.
    pub rate_limit_per_minute: u32,
    /// Hệ số nhân thêm cho giới hạn theo **IP** so với giới hạn theo token.
    ///
    /// IP phải rộng hơn vì nhiều client hợp lệ có thể đi chung một IP (reverse proxy,
    /// NAT, nhiều IDE trên cùng máy). `0` = tắt giới hạn theo IP.
    pub rate_limit_ip_multiplier: u32,
}

impl Default for McpServerConfigSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            http_enabled: false,
            bind: SocketAddr::from(([127, 0, 0, 1], 7879)),
            public_origin: "http://127.0.0.1:7879".to_string(),
            allow_remote: false,
            token_ttl_hours: 8760,
            allowed_hosts: Vec::new(),
            rate_limit_per_minute: 120,
            rate_limit_ip_multiplier: 5,
        }
    }
}

/// Cấu hình `[browser]` — tool browser nội bộ nói thẳng CDP (M26).
///
/// **Mặc định tắt hoàn toàn** (`enabled = false`): bản cài không có Chrome thì vẫn
/// chạy bình thường, và tool browser không xuất hiện trong payload gửi model.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct BrowserConfig {
    /// Bật nhóm tool browser.
    pub enabled: bool,
    /// Đường dẫn tới Chrome/Chromium **đã cài sẵn**.
    ///
    /// Rỗng ⇒ tự phát hiện theo thứ tự: biến môi trường `CHROME` → tên binary trong
    /// `PATH` (`google-chrome`, `chromium`…) → đường dẫn cố định kiểu
    /// `/opt/google/chrome`. Không tìm thấy thì tool báo lỗi rõ ràng.
    ///
    /// **Không bao giờ tải Chrome lúc chạy** — crate `chromiumoxide` được bật với
    /// `default-features = false` nên `chromiumoxide_fetcher` không tồn tại trong
    /// binary (nguyên tắc "cài trước, không tải lúc chạy", xem `docs/decisions.md` D26.2).
    pub executable_path: String,
    /// Origin được phép chạy tool **hành động** ở mức `Confirm` (có "cho phép trong
    /// phiên"). Origin ngoài danh sách này luôn là `Dangerous`.
    ///
    /// Chấp nhận `scheme://host[:port]` và `scheme://*.host[:port]`. Wildcard khớp
    /// **theo ranh giới label**: `*.dev.internal` khớp `api.dev.internal` nhưng
    /// **không** khớp `dev.internal.attacker.com`.
    ///
    /// **Rỗng ⇒ mọi origin ngoài whitelist đều `Dangerous`**; danh sách rỗng không
    /// bao giờ có nghĩa "cho phép tất cả". Đây cũng là nơi duy nhất mở ngoại lệ
    /// loopback (xem `bean-browser::guard`).
    pub allowed_origins: Vec<String>,
    /// Chạy Chrome không có cửa sổ (mặc định `true`).
    pub headless: bool,
    /// Idle bao lâu thì tự tắt Chrome để giải phóng bộ nhớ (giây). `0` ⇒ không tự
    /// tắt, chỉ tắt khi Bean dừng.
    pub idle_timeout_seconds: u32,
    /// Số giây chờ tối đa cho một lần khởi động Chrome.
    pub launch_timeout_seconds: u64,
    /// Kích thước ảnh tối đa cho một lần chụp (byte). Ảnh vượt ngưỡng bị từ chối
    /// kèm thông điệp rõ ràng thay vì âm thầm làm lịch sử phình.
    pub max_image_bytes: usize,
}

impl Default for BrowserConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            executable_path: String::new(),
            allowed_origins: Vec::new(),
            headless: true,
            idle_timeout_seconds: 300,
            launch_timeout_seconds: 30,
            max_image_bytes: 4 * 1024 * 1024,
        }
    }
}

/// Cấu hình `[streamer]` — điều khiển dịch vụ relay RTSP→WebRTC cho camera (M35).
///
/// Kiến trúc: relay chạy **tách tiến trình** (`bean-streamer`, systemd --user qua
/// `scripts/streamerctl`) — bean KHÔNG nhúng server media vào tiến trình chính
/// (SRP: relay giữ slot WebRTC/RTSP riêng, crash của nó không kéo bean). Bean chỉ
/// gọi `streamerctl` qua hai tool `streamer_status` (Safe) và `streamer_control`
/// (Confirm). Không có secret nào trong section này: mật khẩu camera nằm trong
/// `~/.config/bean-streamer/env` (0600), streamer đọc qua `--password-env`.
///
/// **Mặc định tắt** (`enabled = false`): bản cài không có camera thì tool không
/// xuất hiện trong payload gửi model.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct StreamerConfig {
    /// Bật nhóm tool streamer (còn phải có "streamer" trong `[tools].enabled`).
    pub enabled: bool,
    /// Địa chỉ HTTP của relay bean-streamer dạng `host:port` (D33.8).
    ///
    /// `POST /api/streamer/offer` của bean-web forward SDP offer tới
    /// `http://{http}/api/offer` — proxy cùng nguồn gốc để cookie phiên của Bean
    /// là hàng rào duy nhất trước cổng relay không-auth. Route này tồn tại bất kể
    /// `enabled` (UI Camera không phụ thuộc nhóm tool), nên `http` được validate
    /// cả khi tắt. Host có thể là tên máy LAN — relay không nhất thiết cùng máy.
    pub http: String,
    /// Đường dẫn tới script `streamerctl` (tuyệt đối hoặc tương đối với thư mục
    /// chạy bean — production chạy với CWD = repo qua beanctl).
    ///
    /// Spawn trực tiếp bằng argv (không qua shell), script phải có exec bit.
    /// Đường dẫn dài quá 4.096 ký tự bị `validate()` từ chối.
    pub ctl: String,
    /// Số giây chờ tối đa cho một lần gọi `streamerctl`. Quá hạn bị kill —
    /// `systemctl` treo không được giữ slot của agent loop.
    pub timeout_seconds: u64,
    /// Số dòng log mặc định khi tool `streamer_status` được gọi kèm log journald.
    pub logs_tail_lines: u32,
}

impl Default for StreamerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            http: "127.0.0.1:8765".to_string(),
            ctl: "scripts/streamerctl".to_string(),
            timeout_seconds: 30,
            logs_tail_lines: 40,
        }
    }
}

/// Cấu hình `[live]` — ingest live stream từ trình duyệt (webcam / quay màn hình
/// qua WebRTC `sendonly`) và đẩy RTMPS lên nền tảng xã hội (TikTok đầu tiên —
/// D34.x, milestone M36).
///
/// Kiến trúc giống `[streamer]`: `bean-streamer` chạy tiến trình riêng
/// (systemd --user); bean chỉ điều khiển qua tool `live_status`/`live_control`
/// và proxy signaling `/api/live/offer` same-origin. Không có secret trong
/// section này: URL RTMPS đích (kèm stream key) nằm trong env của tiến trình
/// bean-streamer — `BEAN_LIVE_TIKTOK_RTMP_URL` (đặt trong env systemd, không nằm
/// trong bean.toml, không log); trần chờ frame video đầu tiên chỉnh bằng
/// `BEAN_LIVE_PUSH_TIMEOUT_SECONDS` (mặc định 30 giây).
///
/// **Mặc định tắt**: không có ffmpeg hoặc chưa cấu hình thì nhóm tool `live` không
/// xuất hiện trong payload gửi model.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct LiveConfig {
    /// Bật nhóm tool live (`live_status` Safe / `live_control` Dangerous).
    pub enabled: bool,
    /// Địa chỉ HTTP của tiến trình bean-streamer ingest dạng `host:port` (mặc định
    /// `127.0.0.1:8765` — cùng máy với bean, relay chỉ nghe loopback).
    ///
    /// `POST /api/live/offer` của bean-web forward SDP offer tới
    /// `http://{http}/api/live/offer` — cookie phiên của Bean là hàng rào duy nhất.
    pub http: String,
    /// Số giây chờ tối đa cho WebRTC offer→answer (giống streamer).
    pub offer_timeout_seconds: u64,
}

impl Default for LiveConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            http: "127.0.0.1:8765".to_string(),
            offer_timeout_seconds: 30,
        }
    }
}

/// A camera declared in the shared Bean configuration.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CameraFileEntry {
    pub id: String,
    pub name: Option<String>,
    pub url: String,
    pub username: Option<String>,
    pub password_env: Option<String>,
}
