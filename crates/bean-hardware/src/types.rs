//! Kiểu dữ liệu snapshot phần cứng (M39).
//!
//! Mọi nhóm số liệu có `available: bool` + `reason: Option<String>`: nguồn
//! không có/không đọc được ⇒ `available = false` kèm lý do, **không bao giờ**
//! trả 0 (K26). Các trường giá trị đều `Option` — `None` = không đo được,
//! UI hiện "—". Snapshot serialize thành JSONB một cột trong `hw_samples`.

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

/// Định dạng thời điểm chuẩn của module (RFC3339 UTC, độ chính xác giây) —
/// DB lưu TEXT, so sánh chuỗi đúng thứ tự thời gian vì mọi nơi đều dùng một
/// định dạng này.
#[must_use]
pub fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Nhóm CPU.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CpuStatus {
    /// Đọc được `/proc/stat`?
    pub available: bool,
    /// Lý do khi không đọc được.
    pub reason: Option<String>,
    /// %CPU tổng (0..=100) — `None` khi chưa có mẫu trước để lấy delta.
    pub load_pct: Option<f64>,
    /// %CPU từng nhân (cùng thứ tự `cpu0`, `cpu1`, ...).
    pub per_core_pct: Option<Vec<f64>>,
    /// Load average 1/5/15 phút.
    pub load_avg: Option<LoadAverage>,
    /// Nhiệt độ CPU cao nhất trong các sensor hwmon phù hợp (°C).
    pub temp_c: Option<f64>,
    /// Xung nhịp cao nhất (`/proc/cpuinfo`, MHz).
    pub freq_mhz: Option<f64>,
}

/// Load average từ `/proc/loadavg`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct LoadAverage {
    /// Trung bình 1 phút.
    pub one: f64,
    /// Trung bình 5 phút.
    pub five: f64,
    /// Trung bình 15 phút.
    pub fifteen: f64,
}

/// Nhóm RAM/swap từ `/proc/meminfo`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryStatus {
    /// Đọc được `/proc/meminfo`?
    pub available: bool,
    /// Lý do khi không đọc được.
    pub reason: Option<String>,
    /// Tổng RAM (kB).
    pub total_kb: Option<u64>,
    /// RAM khả dụng (kB, cột `MemAvailable`).
    pub available_kb: Option<u64>,
    /// %RAM đang dùng (0..=100).
    pub used_pct: Option<f64>,
    /// Tổng swap (kB) — `None`/0 khi máy không cấu hình swap.
    pub swap_total_kb: Option<u64>,
    /// Swap đang dùng (kB).
    pub swap_used_kb: Option<u64>,
    /// %swap đang dùng (0..=100) — `None` khi không có swap.
    pub swap_used_pct: Option<f64>,
}

/// Nhóm đĩa: dung lượng theo mount (`df -P -k`) + I/O (`/proc/diskstats`) + SMART.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DiskStatus {
    /// Đọc được bảng mount + dung lượng?
    pub available: bool,
    /// Lý do khi không đọc được.
    pub reason: Option<String>,
    /// Từng mount đang theo dõi.
    pub mounts: Vec<DiskMount>,
    /// Trạng thái S.M.A.R.T. (tách riêng vì smartctl cần quyền riêng).
    pub smart: SmartStatus,
}

/// Dung lượng + tốc độ I/O của một mount.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DiskMount {
    /// Điểm gắn, ví dụ `/`.
    pub mount: String,
    /// Tên thiết bị ngắn (basename), ví dụ `sda1`; `""` khi fs ảo.
    pub device: String,
    /// Loại filesystem (từ `/proc/self/mounts`).
    pub fs_type: Option<String>,
    /// Tổng (kB, từ `df -P -k`).
    pub total_kb: Option<u64>,
    /// Đã dùng (kB).
    pub used_kb: Option<u64>,
    /// %đã dùng (0..=100).
    pub used_pct: Option<f64>,
    /// Tốc độ đọc (bytes/s) — delta giữa hai tick; `None` ở tick đầu.
    pub read_bps: Option<f64>,
    /// Tốc độ ghi (bytes/s).
    pub write_bps: Option<f64>,
}

/// S.M.A.R.T. qua `smartctl -j` — NẾU có binary và chạy được.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SmartStatus {
    /// Có ít nhất một ổ đọc được SMART?
    pub available: bool,
    /// Lý do khi không đọc được (thiếu binary, thiếu quyền, không có ổ).
    pub reason: Option<String>,
    /// Từng ổ (nhiều nhất 8 — đủ cho máy cá nhân).
    pub disks: Vec<SmartDisk>,
}

/// Sức khoẻ một ổ từ JSON của `smartctl -j`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SmartDisk {
    /// Tên thiết bị ngắn, ví dụ `sda` (không `/dev/`).
    pub device: String,
    /// Model đã sanitize (whitelist ký tự, tối đa 64 ký tự).
    pub model: Option<String>,
    /// Serial rút gọn — chỉ 4 ký tự cuối (whitelist).
    pub serial_short: Option<String>,
    /// `smart_status.passed` — `None` khi JSON không có trường này.
    pub passed: Option<bool>,
}

/// Nhóm mạng từ `/proc/net/dev`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NetworkStatus {
    /// Đọc được `/proc/net/dev`?
    pub available: bool,
    /// Lý do khi không đọc được.
    pub reason: Option<String>,
    /// Từng interface (kể cả `lo` — UI tự lọc).
    pub interfaces: Vec<NetIface>,
}

/// Bộ đếm một interface.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NetIface {
    /// Tên interface, ví dụ `eth0`.
    pub name: String,
    /// Tổng nhận (bytes) — bộ đếm cộng dồn.
    pub rx_total_bytes: Option<u64>,
    /// Tổng gửi (bytes).
    pub tx_total_bytes: Option<u64>,
    /// Tốc độ nhận (bytes/s) — delta giữa hai tick; `None` ở tick đầu.
    pub rx_bps: Option<f64>,
    /// Tốc độ gửi (bytes/s).
    pub tx_bps: Option<f64>,
    /// Tổng lỗi nhận.
    pub rx_errors: Option<u64>,
    /// Tổng lỗi gửi.
    pub tx_errors: Option<u64>,
    /// Tổng gói nhận bị drop.
    pub rx_dropped: Option<u64>,
    /// Tổng gói gửi bị drop.
    pub tx_dropped: Option<u64>,
}

/// Nhóm GPU qua `nvidia-smi` — NẾU có.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GpuStatus {
    /// `nvidia-smi` có chạy được và trả dữ liệu không.
    pub available: bool,
    /// Lý do khi không đọc được (không cài, không có GPU NVIDIA, lỗi CSV).
    pub reason: Option<String>,
    /// Từng GPU.
    pub gpus: Vec<GpuInfo>,
}

/// Một GPU từ CSV của `nvidia-smi`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GpuInfo {
    /// Chỉ số GPU trong `nvidia-smi`.
    pub index: u32,
    /// Tên đã sanitize (tối đa 64 ký tự).
    pub name: String,
    /// Nhiệt độ (°C) — `None` khi `N/A`.
    pub temp_c: Option<f64>,
    /// %utilization (0..=100).
    pub util_pct: Option<f64>,
    /// VRAM đang dùng (MB).
    pub mem_used_mb: Option<f64>,
    /// Tổng VRAM (MB).
    pub mem_total_mb: Option<f64>,
}

/// Nhóm nguồn/pin từ `/sys/class/power_supply` — NẾU có.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PowerStatus {
    /// Có đọc được ít nhất một nguồn không.
    pub available: bool,
    /// Lý do khi không có (thư mục thiếu, rỗng — desktop không pin cũng vậy).
    pub reason: Option<String>,
    /// Từng nguồn (pin + AC).
    pub sources: Vec<PowerSource>,
}

/// Một nguồn: pin (`BAT*`) hoặc AC (`AC*`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PowerSource {
    /// Tên ngắn đã sanitize, ví dụ `BAT0`, `AC`.
    pub name: String,
    /// `battery` | `ac`.
    pub kind: String,
    /// %pin (0..=100) — chỉ có với battery.
    pub capacity_pct: Option<f64>,
    /// Trạng thái pin (whitelist: `Charging`, `Discharging`, `Full`,
    /// `Not charging`, `Unknown`).
    pub status: Option<String>,
    /// AC đang cắm điện không — chỉ có với ac.
    pub online: Option<bool>,
}

/// Nhóm dịch vụ qua `systemctl is-active` (argv cố định, đọc state không cần root).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ServicesStatus {
    /// `systemctl` có chạy được không (binary tồn tại).
    pub available: bool,
    /// Lý do khi không đọc được.
    pub reason: Option<String>,
    /// Trạng thái từng dịch vụ được theo dõi.
    pub services: Vec<ServiceState>,
}

/// Trạng thái một dịch vụ.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ServiceState {
    /// Tên ngắn trong cấu hình theo dõi, ví dụ `postgresql`.
    pub name: String,
    /// Unit systemd, ví dụ `postgresql.service`.
    pub unit: String,
    /// Chuỗi `is-active` trả về (`active`, `inactive`, `failed`, ...).
    pub state: Option<String>,
    /// `Some(true)` = active; `None` = unit không tồn tại (unavailable).
    pub active: Option<bool>,
}

/// Snapshot đầy đủ một mẫu đo — lưu JSONB trong `hw_samples.metrics`.
/// Nhóm thiếu (mẫu cũ hơn schema, đọc lại từ DB) default về unavailable "—"
/// thay vì làm hỏng cả mẫu — cùng nguyên tắc K26, không bao giờ dữ liệu giả.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HwSnapshot {
    /// Thời điểm lấy mẫu (RFC3339 UTC, giây).
    pub taken_at: String,
    /// Tên máy (`/proc/sys/kernel/hostname`, đã sanitize).
    pub hostname: Option<String>,
    /// CPU.
    #[serde(default)]
    pub cpu: CpuStatus,
    /// RAM/swap.
    #[serde(default)]
    pub memory: MemoryStatus,
    /// Đĩa.
    #[serde(default)]
    pub disks: DiskStatus,
    /// Mạng.
    #[serde(default)]
    pub network: NetworkStatus,
    /// GPU.
    #[serde(default)]
    pub gpu: GpuStatus,
    /// Nguồn/pin.
    #[serde(default)]
    pub power: PowerStatus,
    /// Dịch vụ.
    #[serde(default)]
    pub services: ServicesStatus,
}

impl HwSnapshot {
    /// Dựng snapshot "tắt hoàn toàn" — mọi nhóm unavailable (dùng khi collector
    /// lỗi nặng trước khi đọc được gì; vẫn trung thành với nguyên tắc K26).
    #[must_use]
    pub fn all_unavailable(taken_at: String, reason: &str) -> Self {
        let why = Some(reason.to_owned());
        Self {
            taken_at,
            hostname: None,
            cpu: CpuStatus {
                available: false,
                reason: why.clone(),
                ..CpuStatus::default()
            },
            memory: MemoryStatus {
                available: false,
                reason: why.clone(),
                ..MemoryStatus::default()
            },
            disks: DiskStatus {
                available: false,
                reason: why.clone(),
                ..DiskStatus::default()
            },
            network: NetworkStatus {
                available: false,
                reason: why.clone(),
                ..NetworkStatus::default()
            },
            gpu: GpuStatus {
                available: false,
                reason: why.clone(),
                ..GpuStatus::default()
            },
            power: PowerStatus {
                available: false,
                reason: why.clone(),
                ..PowerStatus::default()
            },
            services: ServicesStatus {
                available: false,
                reason: why,
                ..ServicesStatus::default()
            },
        }
    }
}

/// Làm sạch chuỗi do thiết bị/binary trả về trước khi đưa vào snapshot:
/// **whitelist** ký tự an toàn (chữ/số + vài dấu câu vô hại), cắt tối đa `max`
/// ký tự, trim. Ký tự shell/điều khiển (`;` `|` `$` backtick…), ký tự non-ASCII
/// bị loại — model/serial/hostname là dữ liệu không tin cậy (D36: chỉ whitelist
/// trường, không chuyển output thô).
#[must_use]
pub fn sanitize_label(input: &str, max: usize) -> String {
    input
        .chars()
        .filter(|c| {
            c.is_ascii_alphanumeric()
                || matches!(
                    c,
                    ' ' | '.' | '-' | '_' | '/' | '(' | ')' | '[' | ']' | ',' | ':'
                )
        })
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Làm sạch tên định danh (mount, device, iface, service): alphanumeric
/// + `._-/ ` — chặn ký tự điều khiển và ký tự lạ từ thiết bị.
#[must_use]
pub fn sanitize_ident(input: &str, max: usize) -> String {
    input
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | ' '))
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn snapshot_json_roundtrip_keeps_optional_fields() {
        let snap = HwSnapshot {
            taken_at: "2026-12-16T00:00:00Z".to_owned(),
            hostname: Some("instabox".to_owned()),
            cpu: CpuStatus {
                available: true,
                reason: None,
                load_pct: Some(12.5),
                temp_c: None,
                ..CpuStatus::default()
            },
            ..HwSnapshot::default()
        };
        let json = serde_json::to_string(&snap).unwrap();
        let back: HwSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back, snap);
        // Unavailable không bao giờ sinh số 0 giả: trường thiếu = null.
        assert!(json.contains("\"temp_c\":null"));
    }

    #[test]
    fn sanitize_label_strips_non_ascii_and_control() {
        assert_eq!(
            sanitize_label("NVIDIA GeForce RTX 3090", 64),
            "NVIDIA GeForce RTX 3090"
        );
        assert_eq!(sanitize_label("bad\u{1F600}emoji", 64), "bademoji");
        assert_eq!(sanitize_label("trojan;rm -rf", 64), "trojanrm -rf");
        assert_eq!(sanitize_label("x".repeat(100).as_str(), 8).len(), 8);
    }

    #[test]
    fn sanitize_ident_keeps_path_chars_only() {
        assert_eq!(sanitize_ident("/dev/sda1", 32), "/dev/sda1");
        assert_eq!(sanitize_ident("eth0$();", 32), "eth0");
        assert_eq!(sanitize_ident("ab\u{0}cd", 32), "abcd");
    }
}
