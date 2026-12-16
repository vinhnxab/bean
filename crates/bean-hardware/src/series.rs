//! Trích xuất giá trị metric từ snapshot + giảm mẫu cho REST history.
//!
//! Dùng chung cho máy cảnh báo (alerts.rs) và endpoint
//! `GET /api/hardware/history` (bean-web) — một nơi duy nhất định nghĩa "metric
//! X lấy ở đâu trong snapshot" để hai đường không lệch nhau.

use serde::{Deserialize, Serialize};

use crate::types::HwSnapshot;

/// Metric cho endpoint history — gồm cả 9 metric cảnh báo + 2 tốc độ mạng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryMetric {
    /// %CPU tổng.
    CpuLoad,
    /// Nhiệt độ CPU.
    CpuTemp,
    /// %RAM.
    RamUsedPct,
    /// %swap.
    SwapUsedPct,
    /// %đĩa (scope = mount).
    DiskUsedPct,
    /// Nhiệt độ GPU (max các GPU).
    GpuTemp,
    /// %pin (min các pin).
    BatteryPct,
    /// SMART hỏng (flag 0/1, scope = mount).
    SmartHealth,
    /// Dịch vụ down (flag 0/1, scope = service).
    ServiceDown,
    /// Tốc độ nhận (bytes/s).
    NetRx,
    /// Tốc độ gửi (bytes/s).
    NetTx,
}

impl HistoryMetric {
    /// Parse tên metric từ query param/enum cấu hình.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "cpu_load" => Some(Self::CpuLoad),
            "cpu_temp" => Some(Self::CpuTemp),
            "ram_used_pct" => Some(Self::RamUsedPct),
            "swap_used_pct" => Some(Self::SwapUsedPct),
            "disk_used_pct" => Some(Self::DiskUsedPct),
            "gpu_temp" => Some(Self::GpuTemp),
            "battery_pct" => Some(Self::BatteryPct),
            "smart_health" => Some(Self::SmartHealth),
            "service_down" => Some(Self::ServiceDown),
            "net_rx_bps" => Some(Self::NetRx),
            "net_tx_bps" => Some(Self::NetTx),
            _ => None,
        }
    }

    /// Metric này là dạng phần trăm không (hysteresis 5 điểm %; nhiệt độ dùng 2°C,
    /// flag 0/1 dùng 0). Chuẩn hoá vùng dao động của máy cảnh báo.
    #[must_use]
    pub const fn is_percent(self) -> bool {
        matches!(
            self,
            Self::CpuLoad
                | Self::RamUsedPct
                | Self::SwapUsedPct
                | Self::DiskUsedPct
                | Self::BatteryPct
        )
    }
}

/// Một điểm chuỗi số liệu cho REST.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesPoint {
    /// Thời điểm (RFC3339 UTC).
    pub t: String,
    /// Giá trị — bỏ qua các mẫu `None` (unavailable không thành điểm 0).
    pub v: f64,
}

/// Giá trị hiện thời của một metric trong snapshot. `None` = unavailable
/// (không bao giờ 0 giả — K26).
///
/// * `CpuLoad/CpuTemp/RamUsedPct/SwapUsedPct/GpuTemp/BatteryPct`: scope bị bỏ qua.
/// * `DiskUsedPct/SmartHealth`: scope = mount (mặc định `/`).
/// * `ServiceDown`: scope = tên service (mặc định `postgresql`).
/// * `NetRx/NetTx`: scope = tên interface; bỏ trống ⇒ cộng mọi interface trừ `lo`.
#[must_use]
pub fn metric_value(snap: &HwSnapshot, metric: HistoryMetric, scope: Option<&str>) -> Option<f64> {
    match metric {
        HistoryMetric::CpuLoad => snap.cpu.load_pct,
        HistoryMetric::CpuTemp => snap.cpu.temp_c,
        HistoryMetric::RamUsedPct => snap.memory.used_pct,
        HistoryMetric::SwapUsedPct => snap.memory.swap_used_pct,
        HistoryMetric::DiskUsedPct => {
            let want = scope.unwrap_or("/");
            snap.disks
                .mounts
                .iter()
                .find(|mount| mount.mount == want)
                .and_then(|mount| mount.used_pct)
        }
        HistoryMetric::GpuTemp => {
            snap.gpu
                .gpus
                .iter()
                .filter_map(|gpu| gpu.temp_c)
                .fold(None::<f64>, |max, value| {
                    Some(match max {
                        Some(current) if current >= value => current,
                        _ => value,
                    })
                })
        }
        HistoryMetric::BatteryPct => snap
            .power
            .sources
            .iter()
            .filter(|source| source.kind == "battery")
            .filter_map(|source| source.capacity_pct)
            .fold(None::<f64>, |min, value| {
                Some(match min {
                    Some(current) if current <= value => current,
                    _ => value,
                })
            }),
        HistoryMetric::SmartHealth => smart_failed_flag(snap, scope.unwrap_or("/")),
        HistoryMetric::ServiceDown => {
            let want = scope.unwrap_or("postgresql");
            snap.services
                .services
                .iter()
                .find(|service| service.name == want)
                .and_then(|service| service.active)
                .map(|active| if active { 0.0 } else { 1.0 })
        }
        HistoryMetric::NetRx => net_bps(snap, scope, true),
        HistoryMetric::NetTx => net_bps(snap, scope, false),
    }
}

/// Tên đĩa vật lý cha từ tên partition: `sda1` → `sda`,
/// `nvme0n1p1` → `nvme0n1`, `mmcblk0p2` → `mmcblk0`.
#[must_use]
pub fn parent_disk(device: &str) -> String {
    let mut name = device
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .to_owned();
    if name.ends_with('p')
        && name.len() >= 2
        && name[..name.len() - 1]
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_digit())
    {
        name.pop();
    }
    name
}

/// Flag SMART hỏng cho mount: 1.0 khi ổ cha của mount có `passed = false`,
/// `None` khi không biết (SMART unavailable / không tìm thấy ổ).
fn smart_failed_flag(snap: &HwSnapshot, mount: &str) -> Option<f64> {
    if !snap.disks.smart.available {
        return None;
    }
    let found = snap
        .disks
        .mounts
        .iter()
        .find(|entry| entry.mount == mount)?;
    if found.device.is_empty() {
        return None;
    }
    let disk = parent_disk(&found.device);
    snap.disks
        .smart
        .disks
        .iter()
        .find(|smart| smart.device == disk)
        .and_then(|smart| smart.passed)
        .map(|passed| if passed { 0.0 } else { 1.0 })
}

/// Tốc độ mạng: một interface hoặc tổng mọi interface trừ `lo`.
fn net_bps(snap: &HwSnapshot, scope: Option<&str>, rx: bool) -> Option<f64> {
    match scope {
        Some(name) => snap
            .network
            .interfaces
            .iter()
            .find(|iface| iface.name == name)
            .and_then(|iface| if rx { iface.rx_bps } else { iface.tx_bps }),
        None => snap
            .network
            .interfaces
            .iter()
            .filter(|iface| iface.name != "lo")
            .filter_map(|iface| if rx { iface.rx_bps } else { iface.tx_bps })
            .reduce(|sum, value| sum + value),
    }
}

/// Giảm chuỗi điểm xuống tối đa `max` điểm (bước đều — giữ hình dạng xu hướng).
#[must_use]
pub fn downsample(points: Vec<SeriesPoint>, max: usize) -> Vec<SeriesPoint> {
    if max == 0 || points.len() <= max {
        return points;
    }
    if max == 1 {
        return points.into_iter().last().into_iter().collect();
    }
    // Lấy đều đúng `max` điểm, luôn gồm điểm đầu và điểm cuối (điểm cuối =
    // "hiện tại" cho biểu đồ — step_by(ceil) bỏ sót điểm cuối và thiếu điểm).
    let last_index = points.len() - 1;
    let span = max - 1;
    let mut kept = Vec::with_capacity(max);
    let mut wanted = 0usize;
    for (index, point) in points.into_iter().enumerate() {
        while wanted <= span && last_index * wanted / span < index {
            wanted += 1;
        }
        if wanted > span {
            break;
        }
        if last_index * wanted / span == index {
            kept.push(point);
            wanted += 1;
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::types::{
        CpuStatus, DiskMount, DiskStatus, GpuInfo, GpuStatus, MemoryStatus, NetIface,
        NetworkStatus, PowerSource, PowerStatus, ServiceState, ServicesStatus, SmartDisk,
        SmartStatus,
    };

    fn fixture() -> HwSnapshot {
        HwSnapshot {
            taken_at: "2026-12-16T00:00:00Z".to_owned(),
            hostname: Some("h".to_owned()),
            cpu: CpuStatus {
                available: true,
                load_pct: Some(42.0),
                temp_c: Some(75.0),
                ..CpuStatus::default()
            },
            memory: MemoryStatus {
                available: true,
                used_pct: Some(61.0),
                swap_used_pct: None,
                ..MemoryStatus::default()
            },
            disks: DiskStatus {
                available: true,
                mounts: vec![DiskMount {
                    mount: "/".to_owned(),
                    device: "sda1".to_owned(),
                    used_pct: Some(88.0),
                    ..DiskMount::default()
                }],
                smart: SmartStatus {
                    available: true,
                    disks: vec![SmartDisk {
                        device: "sda".to_owned(),
                        passed: Some(false),
                        ..SmartDisk::default()
                    }],
                    ..SmartStatus::default()
                },
                ..DiskStatus::default()
            },
            network: NetworkStatus {
                available: true,
                interfaces: vec![
                    NetIface {
                        name: "lo".to_owned(),
                        rx_bps: Some(9999.0),
                        ..NetIface::default()
                    },
                    NetIface {
                        name: "eth0".to_owned(),
                        rx_bps: Some(100.0),
                        tx_bps: Some(50.0),
                        ..NetIface::default()
                    },
                ],
                ..NetworkStatus::default()
            },
            gpu: GpuStatus {
                available: true,
                gpus: vec![GpuInfo {
                    index: 0,
                    name: "GPU".to_owned(),
                    temp_c: Some(66.0),
                    ..GpuInfo::default()
                }],
                ..GpuStatus::default()
            },
            power: PowerStatus {
                available: true,
                sources: vec![PowerSource {
                    name: "BAT0".to_owned(),
                    kind: "battery".to_owned(),
                    capacity_pct: Some(18.0),
                    ..PowerSource::default()
                }],
                ..PowerStatus::default()
            },
            services: ServicesStatus {
                available: true,
                services: vec![ServiceState {
                    name: "postgresql".to_owned(),
                    unit: "postgresql.service".to_owned(),
                    state: Some("inactive".to_owned()),
                    active: Some(false),
                }],
                ..ServicesStatus::default()
            },
        }
    }

    #[test]
    fn metric_value_reads_each_source() {
        let snap = fixture();
        assert_eq!(
            metric_value(&snap, HistoryMetric::CpuLoad, None),
            Some(42.0)
        );
        assert_eq!(
            metric_value(&snap, HistoryMetric::CpuTemp, None),
            Some(75.0)
        );
        assert_eq!(
            metric_value(&snap, HistoryMetric::RamUsedPct, None),
            Some(61.0)
        );
        assert_eq!(metric_value(&snap, HistoryMetric::SwapUsedPct, None), None);
        assert_eq!(
            metric_value(&snap, HistoryMetric::DiskUsedPct, Some("/")),
            Some(88.0)
        );
        assert_eq!(
            metric_value(&snap, HistoryMetric::GpuTemp, None),
            Some(66.0)
        );
        assert_eq!(
            metric_value(&snap, HistoryMetric::BatteryPct, None),
            Some(18.0)
        );
        assert_eq!(
            metric_value(&snap, HistoryMetric::SmartHealth, Some("/")),
            Some(1.0)
        );
        assert_eq!(
            metric_value(&snap, HistoryMetric::ServiceDown, Some("postgresql")),
            Some(1.0)
        );
        // lo bị loại khi không có scope.
        assert_eq!(metric_value(&snap, HistoryMetric::NetRx, None), Some(100.0));
        assert_eq!(metric_value(&snap, HistoryMetric::NetTx, None), Some(50.0));
        assert_eq!(
            metric_value(&snap, HistoryMetric::NetRx, Some("eth0")),
            Some(100.0)
        );
        // mount lạ → None (không 0).
        assert_eq!(
            metric_value(&snap, HistoryMetric::DiskUsedPct, Some("/mnt/x")),
            None
        );
    }

    #[test]
    fn parent_disk_handles_nvme_and_sda() {
        assert_eq!(parent_disk("sda1"), "sda");
        assert_eq!(parent_disk("sda"), "sda");
        assert_eq!(parent_disk("nvme0n1p1"), "nvme0n1");
        assert_eq!(parent_disk("mmcblk0p2"), "mmcblk0");
        assert_eq!(parent_disk("vdb"), "vdb");
    }

    #[test]
    fn parse_rejects_unknown_metric() {
        assert!(HistoryMetric::parse("cpu_load").is_some());
        assert!(HistoryMetric::parse("rm -rf /").is_none());
        assert!(HistoryMetric::parse("").is_none());
    }

    #[test]
    fn downsample_keeps_at_most_max_points() {
        let points: Vec<SeriesPoint> = (0..1000)
            .map(|i| SeriesPoint {
                t: format!("t{i}"),
                v: i as f64,
            })
            .collect();
        let small = downsample(points, 300);
        assert_eq!(small.len(), 300);
        assert_eq!(small[0].t, "t0");
        let passthrough: Vec<SeriesPoint> = (0..299)
            .map(|i| SeriesPoint {
                t: format!("t{i}"),
                v: i as f64,
            })
            .collect();
        assert_eq!(downsample(passthrough, 300).len(), 299);
    }
}
