//! Task nền lấy mẫu phần cứng: đọc `/proc` + `/sys` (spawn_blocking), chạy chương
//! trình ngoài (argv cố định), ghi mẫu vào PostgreSQL, đánh giá rule cảnh báo,
//! cập nhật snapshot mới nhất cho tool + REST.
//!
//! * Huỷ êm qua `CancellationToken` (mục 22.13 — mọi task dài nhận token).
//! * Tỉ lệ đọc/ghi tính từ delta giữa hai tick — tick đầu `None`, không 0 giả.
//! * Lỗi store/sink chỉ log, không làm hỏng sampler (D14.12).
//! * Sampler không biết gì về Router — nhận `Arc<dyn AlertSink>` qua constructor.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use bean_db::DbPool;
use bean_security::{AuditEntry, AuditLog};
use bean_tools::AlertSink;
use bean_types::config::HardwareConfig;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use tokio_util::sync::CancellationToken;

use crate::alerts::{AlertEventRecord, Engine, EngineOutcome};
use crate::clock::HardwareClock;
use crate::disks::{self, IoCounters};
use crate::gpu;
use crate::power;
use crate::procfs;
use crate::services;
use crate::store::HwStore;
use crate::types::{
    CpuStatus, HwSnapshot, MemoryStatus, NetIface, NetworkStatus, rfc3339, sanitize_label,
};

/// Khoảng cách hai mẫu `/proc/stat` trong một tick để tính %CPU (ms).
const STAT_DELAY_MS: u64 = 250;

/// Dọn retention mỗi giờ một lần.
const PRUNE_EVERY: ChronoDuration = ChronoDuration::hours(1);

/// Trần ký tự khi đọc một file /proc (đề phòng file lạ phình to).
const MAX_FILE_CHARS: usize = 262_144;

/// Snapshot mới nhất dùng chung cho tool `hardware_status` + REST `/api/hardware`.
pub type HardwareHandle = Arc<RwLock<Option<HwSnapshot>>>;

/// Phụ thuộc của sampler (DIP — thay được trong test).
pub struct SamplerDeps {
    /// `[hardware]` đã validate.
    pub config: HardwareConfig,
    /// Pool DB chung của tiến trình.
    pub pool: DbPool,
    /// Snapshot handle — caller tạo (M39: cùng một `Arc` cho sampler, tool
    /// `hardware_status` và REST, đọc nhất quán).
    pub handle: HardwareHandle,
    /// Kênh gửi cảnh báo mức high (`None` ⇒ chỉ ghi sự kiện).
    pub sink: Option<Arc<dyn AlertSink>>,
    /// Audit log cho mỗi cảnh báo gửi đi (`None` ⇒ bỏ qua).
    pub audit: Option<Arc<AuditLog>>,
    /// Đồng hồ inject.
    pub clock: Arc<dyn HardwareClock>,
    /// Huỷ êm.
    pub cancel: CancellationToken,
}

/// Danh sách rule đang firing — sampler cập nhật sau mỗi tick, REST đọc cho
/// huy hiệu UI. `Arc` riêng (không gộp vào `HardwareHandle`) vì tool
/// `hardware_status` chỉ cần snapshot, không cần trạng thái cảnh báo.
pub type FiringKeys = Arc<RwLock<Vec<String>>>;

/// Cặp trạng thái sampler ↔ REST (M39): snapshot mới nhất + rule đang firing
/// + pool chung để REST đọc lịch sử/sự kiện (`HwStore` dựng per-request, rẻ —
///   chỉ là wrapper pool). `serve` dựng sau khi spawn rồi cắm vào `WebState`;
///   `None` ở `WebState` ⇔ `[hardware].enabled = false` (REST trả 404).
#[derive(Clone)]
pub struct HardwareShared {
    /// Snapshot mới nhất (tool `hardware_status` đọc cùng `Arc` này).
    pub snapshot: HardwareHandle,
    /// Rule đang firing — huy hiệu + dải sự kiện trên UI.
    pub firing: FiringKeys,
    /// Pool DB chung của tiến trình — REST đọc `hw_samples`/`hw_alert_events`.
    pub store_pool: bean_db::DbPool,
}

impl HardwareShared {
    /// Tạo từ task sampler đang chạy — cùng `Arc` với sampler nên REST luôn
    /// đọc nhất quán với tool.
    #[must_use]
    pub fn from_task(task: &SamplerTask, store_pool: bean_db::DbPool) -> Self {
        Self {
            snapshot: task.handle.clone(),
            firing: task.firing_keys.clone(),
            store_pool,
        }
    }
}

/// Task sampler đang chạy — giữ `handle` để chia sẻ snapshot; drop `SamplerTask`
/// không dừng task (task dừng theo `cancel` token).
pub struct SamplerTask {
    /// Chia sẻ snapshot.
    pub handle: HardwareHandle,
    /// Chia sẻ danh sách rule đang firing (M39: REST `/api/hardware`).
    pub firing_keys: FiringKeys,
    join: tokio::task::JoinHandle<()>,
}

impl SamplerTask {
    /// Chờ task kết thúc (dùng trong test sau khi huỷ token).
    pub async fn join(self) {
        let _ = self.join.await;
    }
}

/// Khởi động task nền. `[hardware].enabled` đã được caller kiểm tra.
#[must_use]
pub fn spawn(deps: SamplerDeps) -> SamplerTask {
    let handle = deps.handle.clone();
    let firing_keys: FiringKeys = Arc::new(RwLock::new(Vec::new()));
    let join = tokio::spawn(run(deps, handle.clone(), firing_keys.clone()));
    SamplerTask {
        handle,
        firing_keys,
        join,
    }
}

async fn run(deps: SamplerDeps, handle: HardwareHandle, firing_keys: FiringKeys) {
    let store = HwStore::new(deps.pool.clone());
    let mut sampler = Sampler {
        deps,
        store,
        engine: None,
        engine_ready: false,
        prev_io: None,
        prev_net: None,
        prev_tick: None,
        last_prune: None,
        handle,
        firing_keys,
        hostname: None,
    };
    loop {
        sampler.tick().await;
        let interval = Duration::from_secs(u64::from(sampler.deps.config.sample_interval_seconds));
        tokio::select! {
            biased;
            _ = sampler.deps.cancel.cancelled() => {
                tracing::info!("sampler phần cứng dừng theo token huỷ");
                break;
            }
            _ = tokio::time::sleep(interval) => {}
        }
    }
}

/// Trạng thái vòng lặp sampler.
struct Sampler {
    deps: SamplerDeps,
    store: HwStore,
    /// Máy cảnh báo — dựng muộn (lần tick đầu) để khôi phục firing từ DB.
    engine: Option<Engine>,
    /// Đã thử khôi phục engine chưa (dựng muộn chỉ một lần).
    engine_ready: bool,
    prev_io: Option<IoCounters>,
    prev_net: Option<HashMap<String, (u64, u64)>>,
    prev_tick: Option<DateTime<Utc>>,
    last_prune: Option<DateTime<Utc>>,
    handle: HardwareHandle,
    /// Rule đang firing — cập nhật sau mỗi tick, REST đọc cho huy hiệu.
    firing_keys: FiringKeys,
    hostname: Option<String>,
}

/// Đề mục đọc thô từ `/proc` + `/sys` trong một lượt `spawn_blocking`.
#[derive(Debug, Default)]
pub struct RawSample {
    /// `/proc/stat` mẫu 1.
    pub stat_first: Option<String>,
    /// `/proc/stat` mẫu 2 (sau 250ms).
    pub stat_second: Option<String>,
    /// `/proc/meminfo`.
    pub meminfo: Option<String>,
    /// `/proc/loadavg`.
    pub loadavg: Option<String>,
    /// `/proc/cpuinfo`.
    pub cpuinfo: Option<String>,
    /// `/proc/diskstats`.
    pub diskstats: Option<String>,
    /// `/proc/net/dev`.
    pub netdev: Option<String>,
    /// `/proc/self/mounts`.
    pub mounts: Option<String>,
    /// `/proc/sys/kernel/hostname`.
    pub hostname: Option<String>,
    /// Nhiệt độ CPU từ hwmon (°C).
    pub cpu_temp_c: Option<f64>,
}

/// Một entry nhiệt độ hwmon: (chip, label, °C).
pub type TempEntry = (String, Option<String>, f64);

impl Sampler {
    /// Một tick: đo → lưu → cảnh báo → dọn retention.
    async fn tick(&mut self) {
        let now = self.deps.clock.now();
        let dt_seconds = self
            .prev_tick
            .map(|previous| (now - previous).num_milliseconds() as f64 / 1000.0)
            .unwrap_or(0.0);

        let raw = tokio::task::spawn_blocking(read_raw)
            .await
            .unwrap_or_default();
        if self.hostname.is_none() {
            self.hostname = raw.hostname.as_deref().and_then(procfs::parse_hostname);
        }
        self.ensure_engine().await;

        let cancel = self.deps.cancel.clone();
        let memory = build_memory(&raw);
        let cpu = build_cpu(&raw);
        let network = build_network(&raw, self.prev_net.as_ref(), dt_seconds);
        let disk_status = disks::collect(
            &self.deps.config.disk_mounts,
            raw.mounts.as_deref().unwrap_or_default(),
            raw.diskstats.as_deref().unwrap_or_default(),
            self.prev_io.as_ref(),
            dt_seconds,
            &cancel,
        )
        .await;
        let gpu_status = gpu::collect(&cancel).await;
        let power_status = power::collect(&cancel).await;
        let services_status = services::collect(&cancel).await;

        let snapshot = HwSnapshot {
            taken_at: rfc3339(now),
            hostname: self.hostname.clone(),
            cpu,
            memory,
            disks: disk_status,
            network,
            gpu: gpu_status,
            power: power_status,
            services: services_status,
        };
        if let Ok(mut guard) = self.handle.write() {
            *guard = Some(snapshot.clone());
        }

        if let Err(error) = self
            .store
            .insert_sample(
                &snapshot.taken_at,
                &serde_json::to_value(&snapshot).unwrap_or_default(),
            )
            .await
        {
            tracing::warn!(%error, "không ghi được mẫu phần cứng");
        }
        self.evaluate_alerts(&snapshot, now).await;
        self.prune_retention(now).await;

        self.prev_io = Some(disks::io_counters(
            raw.diskstats.as_deref().unwrap_or_default(),
        ));
        self.prev_net = Some(net_counters(raw.netdev.as_deref().unwrap_or_default()));
        self.prev_tick = Some(now);
    }

    /// Dựng máy cảnh báo một lần: rule + khôi phục trạng thái firing từ DB.
    async fn ensure_engine(&mut self) {
        if self.engine_ready {
            return;
        }
        self.engine_ready = true;
        let rules = self.deps.config.alerts.rules.clone();
        if rules.is_empty() {
            return;
        }
        let mut engine = Engine::new(rules, self.hostname.clone());
        match self.store.latest_event_per_rule().await {
            Ok(latest) => engine.restore(latest),
            Err(error) => tracing::warn!(%error, "không khôi phục được trạng thái cảnh báo"),
        }
        self.engine = Some(engine);
    }

    /// Ghi sự kiện + gửi tin mức high qua sink (lỗi chỉ log — D14.12).
    async fn evaluate_alerts(&mut self, snapshot: &HwSnapshot, now: DateTime<Utc>) {
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        let outcome: EngineOutcome = engine.evaluate(snapshot, now);
        if let Ok(mut guard) = self.firing_keys.write() {
            *guard = engine.firing_rule_keys();
        }
        for event in &outcome.events {
            if let Err(error) = self.store.insert_alert_event(&to_row(event)).await {
                tracing::warn!(%error, "không ghi được sự kiện cảnh báo phần cứng");
            }
        }
        for notification in &outcome.notifications {
            self.notify(notification).await;
        }
    }

    async fn notify(&self, event: &AlertEventRecord) {
        let Some(sink) = self.deps.sink.as_ref() else {
            return;
        };
        let title = if event.state == "resolved" {
            "Phần cứng đã phục hồi".to_owned()
        } else {
            "Cảnh báo phần cứng".to_owned()
        };
        let alert = bean_types::router::Alert {
            severity: bean_types::router::AlertSeverity::High,
            title,
            summary: event.message.clone(),
            risks: Vec::new(),
        };
        match sink.send_alert(&alert).await {
            Ok(()) => {
                if let Some(audit) = self.deps.audit.as_ref() {
                    record_alert_audit(audit, event);
                }
            }
            Err(error) => tracing::warn!(%error, "không gửi được cảnh báo phần cứng"),
        }
    }

    /// Dọn retention mỗi giờ.
    async fn prune_retention(&mut self, now: DateTime<Utc>) {
        if let Some(last) = self.last_prune
            && now - last < PRUNE_EVERY
        {
            return;
        }
        self.last_prune = Some(now);
        let cutoff = now - ChronoDuration::hours(i64::from(self.deps.config.retention_hours));
        match self.store.prune_older_than(&rfc3339(cutoff)).await {
            Ok((samples, alerts)) if samples > 0 || alerts > 0 => {
                tracing::debug!(samples, alerts, "đã dọn dữ liệu phần cứng hết hạn");
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "không dọn được retention phần cứng"),
        }
    }
}

fn to_row(event: &AlertEventRecord) -> crate::store::AlertEventRow {
    crate::store::AlertEventRow {
        id: 0,
        rule_key: event.rule_key.clone(),
        state: event.state.clone(),
        value: event.value,
        severity: event.severity.clone(),
        message: event.message.clone(),
        at: event.at.clone(),
    }
}

/// Ghi audit cho một cảnh báo đã gửi — args chỉ gồm trường phi nhạy cảm.
fn record_alert_audit(audit: &AuditLog, event: &AlertEventRecord) {
    let entry = AuditEntry {
        ts: event.at.clone(),
        session: 0,
        channel: "hardware".to_owned(),
        tool: "hardware_alert".to_owned(),
        args: serde_json::json!({
            "rule": event.rule_key,
            "state": event.state,
            "severity": event.severity,
        }),
        ok: Some(true),
        decision: "warn",
        decided_by: "hardware-sampler".to_owned(),
        error: None,
        artifact: None,
    };
    if let Err(error) = audit.record(&entry) {
        tracing::warn!(%error, "không ghi được audit cho cảnh báo phần cứng");
    }
}

/// Đọc mọi file cần thiết một lượt — trong `spawn_blocking`.
#[must_use]
pub fn read_raw() -> RawSample {
    let stat_first = read_file("/proc/stat");
    std::thread::sleep(Duration::from_millis(STAT_DELAY_MS));
    RawSample {
        stat_first,
        stat_second: read_file("/proc/stat"),
        meminfo: read_file("/proc/meminfo"),
        loadavg: read_file("/proc/loadavg"),
        cpuinfo: read_file("/proc/cpuinfo"),
        diskstats: read_file("/proc/diskstats"),
        netdev: read_file("/proc/net/dev"),
        mounts: read_file("/proc/self/mounts"),
        hostname: read_file("/proc/sys/kernel/hostname"),
        cpu_temp_c: read_cpu_temp_c(),
    }
}

fn read_file(path: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(text.chars().take(MAX_FILE_CHARS).collect())
}

/// CPU: % từ hai mẫu, loadavg, xung nhịp, nhiệt độ.
#[must_use]
pub fn build_cpu(raw: &RawSample) -> CpuStatus {
    let Some(first_text) = raw.stat_first.as_deref() else {
        return CpuStatus {
            available: false,
            reason: Some("không đọc được /proc/stat".to_owned()),
            ..CpuStatus::default()
        };
    };
    let Some(second_text) = raw.stat_second.as_deref() else {
        return CpuStatus {
            available: false,
            reason: Some("không đọc được /proc/stat (mẫu hai)".to_owned()),
            ..CpuStatus::default()
        };
    };
    let first = procfs::parse_stat(first_text);
    let second = procfs::parse_stat(second_text);
    let load_pct = first
        .total
        .zip(second.total)
        .and_then(|(previous, current)| procfs::cpu_pct(previous, current));
    let per_core_pct = if first.cores.len() == second.cores.len() && !first.cores.is_empty() {
        let values: Option<Vec<f64>> = first
            .cores
            .iter()
            .zip(&second.cores)
            .map(|(previous, current)| procfs::cpu_pct(*previous, *current))
            .collect();
        values
    } else {
        None
    };
    let load_avg = raw.loadavg.as_deref().and_then(procfs::parse_loadavg);
    let freq_mhz = raw.cpuinfo.as_deref().and_then(procfs::parse_max_freq_mhz);
    CpuStatus {
        available: true,
        reason: None,
        load_pct,
        per_core_pct,
        load_avg,
        temp_c: raw.cpu_temp_c,
        freq_mhz,
    }
}

/// RAM/swap từ meminfo.
#[must_use]
pub fn build_memory(raw: &RawSample) -> MemoryStatus {
    let Some(info) = raw.meminfo.as_deref().and_then(procfs::parse_meminfo) else {
        return MemoryStatus {
            available: false,
            reason: Some("không đọc được /proc/meminfo".to_owned()),
            ..MemoryStatus::default()
        };
    };
    let swap_used_pct = (info.swap_total_kb > 0)
        .then(|| procfs::used_pct(info.swap_total_kb, info.swap_free_kb))
        .flatten();
    MemoryStatus {
        available: true,
        reason: None,
        total_kb: Some(info.total_kb),
        available_kb: Some(info.available_kb),
        used_pct: procfs::used_pct(info.total_kb, info.available_kb),
        swap_total_kb: Some(info.swap_total_kb),
        swap_used_kb: Some(info.swap_total_kb - info.swap_free_kb.min(info.swap_total_kb)),
        swap_used_pct,
    }
}

/// Mạng: tổng bộ đếm + tốc độ delta giữa hai tick.
#[must_use]
pub fn build_network(
    raw: &RawSample,
    prev: Option<&HashMap<String, (u64, u64)>>,
    dt_seconds: f64,
) -> NetworkStatus {
    let Some(text) = raw.netdev.as_deref() else {
        return NetworkStatus {
            available: false,
            reason: Some("không đọc được /proc/net/dev".to_owned()),
            ..NetworkStatus::default()
        };
    };
    let devices = procfs::parse_net_dev(text);
    let interfaces = devices
        .iter()
        .map(|device| {
            let (rx_bps, tx_bps) = prev
                .and_then(|previous| previous.get(&device.name))
                .and_then(|&(previous_rx, previous_tx)| {
                    procfs::rate_bps(previous_rx, device.rx_bytes, dt_seconds)
                        .zip(procfs::rate_bps(previous_tx, device.tx_bytes, dt_seconds))
                        .map(|(read, write)| (Some(read), Some(write)))
                })
                .unwrap_or((None, None));
            NetIface {
                name: device.name.clone(),
                rx_total_bytes: Some(device.rx_bytes),
                tx_total_bytes: Some(device.tx_bytes),
                rx_bps,
                tx_bps,
                rx_errors: Some(device.rx_errors),
                tx_errors: Some(device.tx_errors),
                rx_dropped: Some(device.rx_dropped),
                tx_dropped: Some(device.tx_dropped),
            }
        })
        .collect();
    NetworkStatus {
        available: true,
        reason: None,
        interfaces,
    }
}

/// Bộ đếm bytes theo interface từ `/proc/net/dev`.
#[must_use]
pub fn net_counters(text: &str) -> HashMap<String, (u64, u64)> {
    procfs::parse_net_dev(text)
        .into_iter()
        .map(|device| (device.name, (device.rx_bytes, device.tx_bytes)))
        .collect()
}

/// Nhiệt độ CPU: quét hwmon, ưu tiên sensor CPU, fallback max mọi sensor.
#[must_use]
pub fn read_cpu_temp_c() -> Option<f64> {
    let mut entries: Vec<TempEntry> = Vec::new();
    let Ok(chips) = std::fs::read_dir("/sys/class/hwmon") else {
        return None;
    };
    for chip_dir in chips.flatten() {
        let chip = std::fs::read_to_string(chip_dir.path().join("name"))
            .map(|text| sanitize_label(&text, 32))
            .unwrap_or_default();
        let Ok(files) = std::fs::read_dir(chip_dir.path()) else {
            continue;
        };
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().to_string();
            if !name.starts_with("temp") || !name.ends_with("_input") {
                continue;
            }
            let Ok(value) = std::fs::read_to_string(file.path()) else {
                continue;
            };
            let Ok(milli) = value.trim().parse::<f64>() else {
                continue;
            };
            if !milli.is_finite() {
                continue;
            }
            let label = std::fs::read_to_string(
                file.path().with_file_name(name.replace("_input", "_label")),
            )
            .ok()
            .map(|text| sanitize_label(&text, 32));
            entries.push((chip.clone(), label, milli / 1000.0));
        }
    }
    pick_cpu_temp(&entries)
}

/// Chọn nhiệt độ "CPU" từ danh sách sensor: ưu tiên chip/label liên quan CPU
/// (coretemp, k10temp, zenpower, cpu_thermal, Package/Tdie/Tctl); fallback max
/// mọi sensor. Máy không có sensor ⇒ `None` (không 0°C giả).
#[must_use]
pub fn pick_cpu_temp(entries: &[TempEntry]) -> Option<f64> {
    let max = |filter: fn(&TempEntry) -> bool| -> Option<f64> {
        entries
            .iter()
            .filter(|entry| filter(entry))
            .map(|(_, _, value)| *value)
            .fold(None::<f64>, |best, value| {
                Some(match best {
                    Some(current) if current >= value => current,
                    _ => value,
                })
            })
    };
    max(is_cpu_sensor).or_else(|| max(|_| true))
}

fn is_cpu_sensor(entry: &TempEntry) -> bool {
    let chip = entry.0.to_ascii_lowercase();
    let label = entry
        .1
        .as_ref()
        .map(|text| text.to_ascii_lowercase())
        .unwrap_or_default();
    chip.contains("coretemp")
        || chip.contains("k10temp")
        || chip.contains("zenpower")
        || chip.contains("cpu_thermal")
        || label.contains("package")
        || label.contains("tdie")
        || label.contains("tctl")
        || label.contains("cpu")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::clock::FixedClock;

    fn raw_fixture() -> RawSample {
        RawSample {
            stat_first: Some("cpu  100 0 100 600 0 0 0 0 0 0\ncpu0 50 0 50 300 0 0 0 0 0 0\n".to_owned()),
            stat_second: Some("cpu  160 0 100 640 0 0 0 0 0 0\ncpu0 90 0 50 340 0 0 0 0 0 0\n".to_owned()),
            meminfo: Some("MemTotal: 1000000 kB\nMemAvailable: 250000 kB\nSwapTotal: 100000 kB\nSwapFree: 50000 kB\n".to_owned()),
            loadavg: Some("1.5 1.0 0.5 1/100 200".to_owned()),
            cpuinfo: Some("cpu MHz\t\t: 2800.000\n".to_owned()),
            diskstats: Some("   8       1 sda1 100 0 1000 0 100 0 2000 0 0 0 0\n".to_owned()),
            netdev: Some("  eth0: 1000 10 2 3 0 0 0 0  2000 20 4 5 0 0 0 0\n".to_owned()),
            mounts: Some("/dev/sda1 / ext4 rw 0 0\n".to_owned()),
            hostname: Some("host1\n".to_owned()),
            cpu_temp_c: Some(55.5),
        }
    }

    #[test]
    fn build_cpu_computes_pct_from_two_samples() {
        let status = build_cpu(&raw_fixture());
        assert!(status.available);
        // busy 200→260 (+60), total 800→900 (+100) ⇒ 60%
        assert_eq!(status.load_pct, Some(60.0));
        assert_eq!(status.per_core_pct, Some(vec![50.0]));
        assert_eq!(status.load_avg.map(|l| l.one), Some(1.5));
        assert_eq!(status.freq_mhz, Some(2800.0));
        assert_eq!(status.temp_c, Some(55.5));
    }

    #[test]
    fn build_cpu_unavailable_without_proc_stat() {
        let mut raw = raw_fixture();
        raw.stat_first = None;
        let status = build_cpu(&raw);
        assert!(!status.available);
        assert!(status.reason.is_some());
        assert_eq!(status.load_pct, None);
    }

    #[test]
    fn build_memory_pct_and_swap() {
        let status = build_memory(&raw_fixture());
        assert!(status.available);
        assert_eq!(status.used_pct, Some(75.0));
        assert_eq!(status.swap_total_kb, Some(100_000));
        assert_eq!(status.swap_used_kb, Some(50_000));
        assert_eq!(status.swap_used_pct, Some(50.0));
    }

    #[test]
    fn memory_without_swap_has_no_zero_fake() {
        let mut raw = raw_fixture();
        raw.meminfo = Some("MemTotal: 1000 kB\nMemAvailable: 500 kB\n".to_owned());
        let status = build_memory(&raw);
        assert_eq!(status.swap_used_pct, None, "không swap ⇒ None, không 0");
    }

    #[test]
    fn network_rates_none_on_first_tick_then_delta() {
        let raw = raw_fixture();
        let first = build_network(&raw, None, 30.0);
        assert_eq!(first.interfaces[0].rx_bps, None, "tick đầu không 0 giả");
        assert_eq!(first.interfaces[0].rx_total_bytes, Some(1000));

        // prev = 0 (không phải chính raw hiện tại — delta 0 thì không có tốc độ).
        let counters: HashMap<String, (u64, u64)> =
            std::iter::once(("eth0".to_owned(), (0u64, 0u64))).collect();
        let second = build_network(&raw, Some(&counters), 30.0);
        assert_eq!(second.interfaces[0].rx_bps, Some(1000.0 / 30.0));
        assert_eq!(second.interfaces[0].tx_bps, Some(2000.0 / 30.0));
    }

    #[test]
    fn network_unavailable_keeps_reason() {
        let mut raw = raw_fixture();
        raw.netdev = None;
        let status = build_network(&raw, None, 30.0);
        assert!(!status.available);
        assert!(status.reason.is_some());
    }

    #[test]
    fn pick_cpu_temp_prefers_cpu_sensors() {
        let entries: Vec<TempEntry> = vec![
            ("acpitz".to_owned(), None, 45.0),
            ("coretemp".to_owned(), Some("Package id 0".to_owned()), 72.0),
            ("coretemp".to_owned(), Some("Core 0".to_owned()), 68.0),
            ("nvme".to_owned(), Some("Composite".to_owned()), 51.0),
        ];
        assert_eq!(pick_cpu_temp(&entries), Some(72.0));
        assert_eq!(pick_cpu_temp(&[]), None);
        assert_eq!(
            pick_cpu_temp(&[("nvme".to_owned(), None, 51.0)]),
            Some(51.0),
            "fallback max mọi sensor"
        );
    }

    #[tokio::test]
    async fn sampler_stops_on_cancel_and_never_panics_without_pg() {
        // PG không tồn tại ⇒ store lỗi chỉ log, sampler vẫn đo và cập nhật handle.
        let cancel = CancellationToken::new();
        let deps = SamplerDeps {
            config: HardwareConfig::default(),
            pool: fresh_pool().await,
            handle: Arc::new(RwLock::new(None)),
            sink: None,
            audit: None,
            clock: Arc::new(FixedClock::at(chrono::Utc::now())),
            cancel: cancel.clone(),
        };
        let task = spawn(deps);
        // Tick đầu chạy ngay; chờ handle có snapshot.
        for _ in 0..50 {
            if task
                .handle
                .read()
                .map(|guard| guard.is_some())
                .unwrap_or(false)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let snap = task.handle.read().unwrap().clone();
        assert!(snap.is_some(), "tick đầu phải có snapshot (dù store lỗi)");
        // Snapshot phải nhất quán: nhóm unavailable kèm lý do.
        let snap = snap.unwrap();
        if !snap.cpu.available {
            assert!(snap.cpu.reason.is_some());
        }
        cancel.cancel();
        task.join().await;
    }

    #[tokio::test]
    async fn sampler_sends_high_alerts_and_keeps_running_when_sink_fails() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        #[derive(Default)]
        struct FailingSink(AtomicUsize);
        #[async_trait::async_trait]
        impl AlertSink for FailingSink {
            async fn send_alert(&self, _alert: &bean_types::router::Alert) -> Result<(), String> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err("kênh chính đang chết".to_owned())
            }
        }

        // Engine cần 2 mẫu liên tiếp vượt ngưỡng mới firing (for_seconds=0 ⇒
        // mẫu thứ hai); rút ngắn interval để test không chờ 30 giây.
        // Rule ram_used_pct > 0 for_seconds=0: mọi mẫu có RAM đều firing.
        let config = HardwareConfig {
            enabled: true,
            sample_interval_seconds: 1,
            alerts: bean_types::config::HardwareAlertsConfig {
                alert_channel: "web".to_owned(),
                alert_chat_id: "web:admin".to_owned(),
                rules: vec![bean_types::config::HardwareAlertRule {
                    metric: bean_types::config::AlertMetric::RamUsedPct,
                    op: bean_types::config::AlertOp::Gt,
                    threshold: 0.0,
                    for_seconds: 0,
                    severity: bean_types::config::AlertSeverity::High,
                    mount: String::new(),
                    service: String::new(),
                }],
            },
            ..HardwareConfig::default()
        };
        let sink = Arc::new(FailingSink::default());
        let cancel = CancellationToken::new();
        let deps = SamplerDeps {
            config,
            pool: fresh_pool().await,
            handle: Arc::new(RwLock::new(None)),
            sink: Some(sink.clone() as Arc<dyn AlertSink>),
            audit: None,
            clock: Arc::new(FixedClock::at(chrono::Utc::now())),
            cancel: cancel.clone(),
        };
        let task = spawn(deps);
        for _ in 0..100 {
            let attempts = sink.0.load(Ordering::SeqCst);
            if attempts > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            sink.0.load(Ordering::SeqCst) >= 1,
            "high phải được đẩy vào sink"
        );
        // Sink chết nhưng sampler vẫn chạy: snapshot tiếp tục được cập nhật.
        assert!(task.handle.read().unwrap().is_some());
        cancel.cancel();
        task.join().await;
    }

    async fn fresh_pool() -> DbPool {
        // Pool lười trỏ cổng chết — mọi query lỗi nhanh (acquire_timeout 200ms),
        // sampler phải chịu được (lỗi chỉ log) mà không treo test.
        use sqlx::postgres::PgConnectOptions;
        let options = PgConnectOptions::new()
            .host("127.0.0.1")
            .port(1)
            .username("bean")
            .database("khong_co");
        sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_millis(200))
            .connect_lazy_with(options)
    }
}
