//! Cấu hình `[hardware]` — giám sát phần cứng máy đang chạy Bean (M39).
//!
//! **Mặc định tắt** (`enabled = false`): sampler nền, tool `hardware_status` và
//! REST `/api/hardware*` đều không tồn tại khi tắt — đúng mô hình `[streamer]`/`[live]`.
//!
//! # Bất biến
//!
//! * **Chỉ đọc**: không có trường cấu hình nào điều khiển phần cứng (quạt, ép xung,
//!   tắt máy…). Mọi nguồn dữ liệu là đọc `/proc`, `/sys` hoặc chạy chương trình
//!   ngoài **argv cố định** với đầu ra chỉ đọc (D14.5, D36.x).
//! * Nguồn thiếu/không đọc được ⇒ `unavailable` kèm lý do, **không bao giờ** trả 0
//!   (bài học K26: số 0 bịa ra sai lệch hơn cả "không có dữ liệu").
//! * Alert mặc định tắt, danh sách rule rỗng ⇒ không cảnh báo gì.

use serde::{Deserialize, Serialize};

/// Khoảng lấy mẫu mặc định (giây).
pub const DEFAULT_SAMPLE_INTERVAL_SECONDS: u32 = 30;

/// Trần dưới của `sample_interval_seconds` — lấy dày hơn gây I/O `/proc` vô ích.
pub const MIN_SAMPLE_INTERVAL_SECONDS: u32 = 10;

/// Trần trên của `sample_interval_seconds` — thưa hơn 1 giờ mất cảnh báo theo ngưỡng.
pub const MAX_SAMPLE_INTERVAL_SECONDS: u32 = 3600;

/// Retention mặc định của `hw_samples`/`hw_alert_events` (giờ) = 7 ngày.
pub const DEFAULT_RETENTION_HOURS: u32 = 168;

/// Trần dưới của `retention_hours` — biểu đồ 24 giờ cần dữ liệu sống ít nhất 1 tuần.
pub const MIN_RETENTION_HOURS: u32 = 168;

/// Trần trên của `retention_hours` — 1 năm là hơn đủ cho máy cá nhân, dữ liệu cũ
/// hơn chỉ phình bảng không ai đọc.
pub const MAX_RETENTION_HOURS: u32 = 8_760;

/// `for_seconds` mặc định của rule — giá trị phải vượt ngưỡng liên tục 5 phút
/// trước khi báo, chặn nhiễu nháy ngắn.
pub const DEFAULT_RULE_FOR_SECONDS: u64 = 300;

/// Metric của rule cảnh báo — **enum cố định**, không cho cấu hình metric lạ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertMetric {
    /// Nhiệt độ CPU (°C).
    CpuTemp,
    /// Tải CPU tổng (%).
    CpuLoad,
    /// RAM đã dùng (%).
    RamUsedPct,
    /// Swap đã dùng (%).
    SwapUsedPct,
    /// Đĩa đã dùng (%) — rule phải khai `mount`.
    DiskUsedPct,
    /// Nhiệt độ GPU (°C).
    GpuTemp,
    /// Pin còn lại (%).
    BatteryPct,
    /// S.M.A.R.T. — giá trị `1` = PASSED, `0` = khác; rule phải khai `mount`.
    SmartHealth,
    /// Dịch vụ systemd — giá trị `1` = down, `0` = active; rule phải khai `service`.
    ServiceDown,
}

impl AlertMetric {
    /// Tên metric dạng chuỗi — dùng làm phần đầu của `rule_key`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CpuTemp => "cpu_temp",
            Self::CpuLoad => "cpu_load",
            Self::RamUsedPct => "ram_used_pct",
            Self::SwapUsedPct => "swap_used_pct",
            Self::DiskUsedPct => "disk_used_pct",
            Self::GpuTemp => "gpu_temp",
            Self::BatteryPct => "battery_pct",
            Self::SmartHealth => "smart_health",
            Self::ServiceDown => "service_down",
        }
    }

    /// Khoảng `[min, max]` hợp lý của `threshold` theo metric (D36.x).
    ///
    /// Phần trăm 0..=100, nhiệt độ 0..=150 °C, hai metric kiểu cờ 0..=1.
    #[must_use]
    pub fn threshold_range(self) -> (f64, f64) {
        match self {
            Self::CpuTemp | Self::GpuTemp => (0.0, 150.0),
            Self::SmartHealth | Self::ServiceDown => (0.0, 1.0),
            // cpu_load, ram/swap/disk_used_pct, battery_pct đều là phần trăm.
            _ => (0.0, 100.0),
        }
    }

    /// Metric này có yêu cầu khai `mount` không (disk_used_pct, smart_health).
    #[must_use]
    pub fn requires_mount(self) -> bool {
        matches!(self, Self::DiskUsedPct | Self::SmartHealth)
    }

    /// Metric này có yêu cầu khai `service` không (service_down).
    #[must_use]
    pub fn requires_service(self) -> bool {
        self == Self::ServiceDown
    }

    /// Metric kiểu phần trăm — hysteresis tính theo % (5%); nhiệt độ theo °C (2).
    #[must_use]
    pub fn is_percent(self) -> bool {
        !matches!(self, Self::CpuTemp | Self::GpuTemp)
    }
}

/// Toán tử so sánh của rule: báo khi giá trị **vượt** (`gt`) hoặc **thấp hơn** (`lt`)
/// ngưỡng. `lt` dùng cho battery_pct/smart_health.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertOp {
    /// Giá trị > threshold.
    Gt,
    /// Giá trị < threshold.
    Lt,
}

impl AlertOp {
    /// Tên dạng chuỗi cho `rule_key`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gt => "gt",
            Self::Lt => "lt",
        }
    }
}

/// Mức nghiêm trọng của rule. Chỉ `high` gửi trực tiếp qua `AlertSink`
/// (D14.11/D36.x); `low`/`medium` chỉ nằm trong UI và lịch sử sự kiện.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertSeverity {
    /// Chỉ hiện UI.
    Low,
    /// Chỉ hiện UI (mặc định của rule).
    #[default]
    Medium,
    /// Gửi thẳng kênh chính qua `AlertSink`.
    High,
}

impl AlertSeverity {
    /// Có gửi cảnh báo trực tiếp qua kênh chính không (D14.11 — một chỗ duy nhất).
    #[must_use]
    pub fn needs_direct_alert(self) -> bool {
        self == Self::High
    }

    /// Tên dạng chuỗi.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// Một rule cảnh báo trong `[[hardware.alerts.rules]]`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HardwareAlertRule {
    /// Metric giám sát (enum cố định).
    pub metric: AlertMetric,
    /// Toán tử so với `threshold`.
    pub op: AlertOp,
    /// Ngưỡng kích hoạt — khoảng hợp lý kiểm ở `validate()` theo metric.
    pub threshold: f64,
    /// Giá trị phải vượt ngưỡng liên tục bao nhiêu giây trước khi báo.
    /// Mặc định 300; quá hạn chặn nhiễu nháy, ≤ 1 ngày.
    #[serde(default = "default_for_seconds")]
    pub for_seconds: u64,
    /// Mức nghiêm trọng — mặc định `medium` (chỉ hiện UI, không gửi kênh chính).
    #[serde(default)]
    pub severity: AlertSeverity,
    /// Mount point áp dụng — bắt buộc cho `disk_used_pct`/`smart_health`
    /// (ví dụ `"/"`), phải bỏ trống với metric khác.
    #[serde(default)]
    pub mount: String,
    /// Tên unit systemd — bắt buộc cho `service_down` (ví dụ `"postgresql"`),
    /// phải bỏ trống với metric khác.
    #[serde(default)]
    pub service: String,
}

fn default_for_seconds() -> u64 {
    DEFAULT_RULE_FOR_SECONDS
}

impl HardwareAlertRule {
    /// Định danh rule trong phạm vi cấu hình: `metric:scope` — dùng làm khoá
    /// máy trạng thái, chống rule trùng và khôi phục firing sau restart.
    #[must_use]
    pub fn rule_key(&self) -> String {
        let scope = if self.metric.requires_mount() {
            self.mount.trim()
        } else if self.metric.requires_service() {
            self.service.trim()
        } else {
            "-"
        };
        format!("{}:{}:{}", self.metric.as_str(), scope, self.op.as_str())
    }
}

/// Cấu hình `[hardware.alerts]` — cảnh báo theo ngưỡng. **Mặc định tắt** và
/// rule rỗng ⇒ hoàn toàn im lặng (không task, không ghi bảng, không tin).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct HardwareAlertsConfig {
    /// Kênh nhận cảnh báo `high` (thường là kênh chính Telegram/web của bạn).
    /// Rỗng ⇒ không gửi trực tiếp; phải đi cùng `alert_chat_id`.
    pub alert_channel: String,
    /// `chat_id` của kênh cảnh báo. Rỗng ⇒ không gửi trực tiếp.
    pub alert_chat_id: String,
    /// Danh sách rule. Rỗng = không cảnh báo.
    pub rules: Vec<HardwareAlertRule>,
}

/// Cấu hình `[hardware]` — giám sát phần cứng read-only (M39).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct HardwareConfig {
    /// Bật sampler nền + tool `hardware_status` + REST `/api/hardware*`.
    pub enabled: bool,
    /// Chu kỳ lấy mẫu (giây), 10..=3600.
    pub sample_interval_seconds: u32,
    /// Dữ liệu sống tối đa (giờ), tối thiểu 168. Cả `hw_samples` lẫn
    /// `hw_alert_events` — dọn định kỳ trong sampler.
    pub retention_hours: u32,
    /// Danh sách mount giám sát dung lượng/I-O. Rỗng = tự phát hiện từ
    /// `/proc/self/mounts`, bỏ tmpfs/overlay/squashfs/virtual fs.
    pub disk_mounts: Vec<String>,
    /// Cảnh báo theo ngưỡng — mặc định tắt, rule rỗng.
    pub alerts: HardwareAlertsConfig,
}

impl Default for HardwareConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            sample_interval_seconds: DEFAULT_SAMPLE_INTERVAL_SECONDS,
            retention_hours: DEFAULT_RETENTION_HOURS,
            disk_mounts: Vec::new(),
            alerts: HardwareAlertsConfig::default(),
        }
    }
}
