use serde::Serialize;
use ts_rs::TS;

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
