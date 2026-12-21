//! Tool `hardware_status` — **chỉ đọc** (M39, D36).
//!
//! * `Risk::Safe` (mục 7.2 — đọc, không đổi gì), tag `HARDWARE_TAG`:
//!   role monitor phải được cấp tường minh, admin (`*`) tự thấy.
//! * Không bọc untrusted (D32.2 — dữ liệu nội bộ lõi); chuỗi do thiết bị trả
//!   về đã qua whitelist/sanitize ở tầng parse.
//! * Không tham số — reject mọi tham số thừa (`deny_unknown_fields`).
//! * Không có hành động nào: tool này không có đường ghi, không chạy lệnh.
//!
//! Nguồn snapshot nằm sau trait [`HardwareSource`] (DIP, theo mẫu
//! `SystemStatusSource` của bean-tools) — test thay bằng stub.

use std::sync::Arc;

use bean_tools::typed::TypedTool;
use bean_tools::{Risk, Tool};
use bean_types::config::HARDWARE_TAG;
use schemars::JsonSchema;
use serde::Deserialize;

use crate::sampler::HardwareHandle;
use crate::store::HwStore;
use crate::types::HwSnapshot;

/// Nguồn snapshot cho tool — tách khỏi `HardwareHandle` để test stub được.
/// Async vì nguồn DB (`CompositeSource`) phải truy vấn PostgreSQL khi bộ nhớ
/// trong rỗng (ví dụ `bean chat` — tiến trình không chạy sampler).
#[async_trait::async_trait]
pub trait HardwareSource: Send + Sync {
    /// Snapshot mới nhất; `None` khi chưa có mẫu nào ở bất kỳ nguồn nào.
    async fn latest(&self) -> Option<HwSnapshot>;
}

#[async_trait::async_trait]
impl HardwareSource for HardwareHandle {
    async fn latest(&self) -> Option<HwSnapshot> {
        self.read().ok().and_then(|guard| guard.clone())
    }
}

/// Nguồn ghép: thử bộ nhớ trong trước (serve — sampler cập nhật liên tục, dữ liệu
/// nóng), rỗng thì đọc mẫu mới nhất từ PostgreSQL (`bean chat` không chạy sampler
/// nhưng DB vẫn có lịch sử từ tiến trình `serve`). Lỗi DB hoặc JSON lạ → `None`
/// (fail-open, K26 — không bao giờ trả dữ liệu giả).
pub struct CompositeSource {
    memory: Option<HardwareHandle>,
    store: Option<HwStore>,
}

impl CompositeSource {
    /// Ghép handle bộ nhớ trong (tuỳ chọn) với kho DB (tuỳ chọn).
    #[must_use]
    pub fn new(memory: Option<HardwareHandle>, store: Option<HwStore>) -> Self {
        Self { memory, store }
    }
}

#[async_trait::async_trait]
impl HardwareSource for CompositeSource {
    async fn latest(&self) -> Option<HwSnapshot> {
        if let Some(handle) = &self.memory
            && let Some(snapshot) = handle.read().ok().and_then(|guard| guard.clone())
        {
            return Some(snapshot);
        }
        let sample = self.store.as_ref()?.load_latest().await.ok()??;
        serde_json::from_value::<HwSnapshot>(sample.metrics).ok()
    }
}

/// Tham số của `hardware_status` — không có gì (chỉ đọc toàn bộ).
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HardwareStatusParams {}

/// Dựng tool `hardware_status` gắn với nguồn snapshot.
#[must_use]
pub fn hardware_status(source: Arc<dyn HardwareSource>) -> Arc<dyn Tool> {
    Arc::new(
        TypedTool::new(
            "hardware_status",
            Risk::Safe,
            move |_ctx: &bean_tools::ToolCtx, _params: HardwareStatusParams| {
                let source = source.clone();
                async move {
                    Ok(match source.latest().await {
                        Some(snapshot) => render(&snapshot),
                        None => "Chưa có mẫu đo nào — bộ nhớ trong rỗng và bảng lịch sử \
                             hw_samples trong PostgreSQL cũng trống. Sampler chưa từng chạy \
                             (kiểm tra [hardware].enabled và tiến trình `bean serve`) hoặc \
                             dữ liệu đã bị dọn hết theo retention."
                            .to_owned(),
                    })
                }
            },
        )
        .description(
            "Xem tình trạng phần cứng máy đang chạy Bean: CPU (tải, nhiệt độ), RAM/swap, \
             đĩa (dung lượng, tốc độ I/O, SMART), mạng (tốc độ, lỗi, drop), GPU, \
             nguồn/pin và trạng thái dịch vụ (PostgreSQL, bean, bean-streamer). \
             Chỉ đọc — không có hành động điều khiển phần cứng.",
        )
        .requires_tags([HARDWARE_TAG]),
    )
}

/// Toàn bộ tool của crate — dùng cho đăng ký + hồi quy registry (không có tool ghi).
#[must_use]
pub fn tools(source: Arc<dyn HardwareSource>) -> Vec<Arc<dyn Tool>> {
    vec![hardware_status(source)]
}

/// Render snapshot thành văn bản gọn cho model (text thuần; group unavailable
/// hiện "— kèm lý do", không bao giờ hiện 0).
#[must_use]
pub fn render(snapshot: &HwSnapshot) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "Phần cứng {} (mẫu {}):",
        snapshot.hostname.as_deref().unwrap_or("(không rõ tên máy)"),
        snapshot.taken_at
    ));

    if snapshot.cpu.available {
        let load = format_opt(snapshot.cpu.load_pct, "%");
        let temp = format_opt(snapshot.cpu.temp_c, "°C");
        lines.push(format!("- CPU: tải {load}, nhiệt {temp}"));
        if let Some(avg) = snapshot.cpu.load_avg {
            lines.push(format!(
                "- Load average: {:.2} / {:.2} / {:.2} (1/5/15 phút)",
                avg.one, avg.five, avg.fifteen
            ));
        }
    } else {
        lines.push(format!(
            "- CPU: — ({})",
            snapshot.cpu.reason.as_deref().unwrap_or("không rõ lý do")
        ));
    }

    if snapshot.memory.available {
        let ram = format_opt(snapshot.memory.used_pct, "%");
        let swap = match snapshot.memory.swap_used_pct {
            Some(value) => format!("{value:.1}%"),
            None => "không có swap".to_owned(),
        };
        let total_mb = snapshot
            .memory
            .total_kb
            .map(|kb| kb / 1024)
            .map(|mb| format!("{mb} MB"))
            .unwrap_or_else(|| "—".to_owned());
        lines.push(format!(
            "- RAM: {ram} đang dùng (tổng {total_mb}), swap: {swap}"
        ));
    } else {
        lines.push(format!(
            "- RAM: — ({})",
            snapshot
                .memory
                .reason
                .as_deref()
                .unwrap_or("không rõ lý do")
        ));
    }

    if snapshot.disks.available {
        if snapshot.disks.mounts.is_empty() {
            lines.push("- Đĩa: không có mount thật nào đọc được (container?)".to_owned());
        }
        for mount in &snapshot.disks.mounts {
            let used = format_opt(mount.used_pct, "%");
            let total_gb = mount
                .total_kb
                .map(|kb| format!("{:.1} GB", kb as f64 / 1_048_576.0))
                .unwrap_or_else(|| "—".to_owned());
            let io = match (mount.read_bps, mount.write_bps) {
                (Some(read), Some(write)) => format!(
                    ", I/O {}B/s đọc / {}B/s ghi",
                    format_number(read),
                    format_number(write)
                ),
                _ => String::new(),
            };
            lines.push(format!(
                "- Đĩa {}: {used} (tổng {total_gb}){io}",
                mount.mount
            ));
        }
        if snapshot.disks.smart.available {
            for disk in &snapshot.disks.smart.disks {
                let health = match disk.passed {
                    Some(true) => "PASSED",
                    Some(false) => "HỎNG",
                    None => "—",
                };
                lines.push(format!("- SMART {}: {health}", disk.device));
            }
        } else {
            lines.push(format!(
                "- SMART: — ({})",
                snapshot
                    .disks
                    .smart
                    .reason
                    .as_deref()
                    .unwrap_or("không rõ lý do")
            ));
        }
    } else {
        lines.push(format!(
            "- Đĩa: — ({})",
            snapshot.disks.reason.as_deref().unwrap_or("không rõ lý do")
        ));
    }

    if snapshot.network.available {
        let mut active: Vec<String> = snapshot
            .network
            .interfaces
            .iter()
            .filter(|iface| iface.name != "lo")
            .map(|iface| {
                let rx = format_opt(iface.rx_bps, "B/s");
                let tx = format_opt(iface.tx_bps, "B/s");
                format!("{} (nhận {rx}, gửi {tx})", iface.name)
            })
            .collect();
        if active.is_empty() {
            active.push("(chỉ có lo)".to_owned());
        }
        lines.push(format!("- Mạng: {}", active.join("; ")));
    } else {
        lines.push(format!(
            "- Mạng: — ({})",
            snapshot
                .network
                .reason
                .as_deref()
                .unwrap_or("không rõ lý do")
        ));
    }

    if snapshot.gpu.available {
        for gpu in &snapshot.gpu.gpus {
            lines.push(format!(
                "- GPU{} {}: nhiệt {}, tải {}",
                gpu.index,
                gpu.name,
                format_opt(gpu.temp_c, "°C"),
                format_opt(gpu.util_pct, "%")
            ));
        }
    } else {
        lines.push(format!(
            "- GPU: — ({})",
            snapshot.gpu.reason.as_deref().unwrap_or("không rõ lý do")
        ));
    }

    if snapshot.power.available {
        for source in &snapshot.power.sources {
            match source.kind.as_str() {
                "battery" => lines.push(format!(
                    "- Pin {}: {} ({})",
                    source.name,
                    format_opt(source.capacity_pct, "%"),
                    source.status.as_deref().unwrap_or("Unknown")
                )),
                _ => lines.push(format!(
                    "- Nguồn {}: {}",
                    source.name,
                    match source.online {
                        Some(true) => "đang cắm điện",
                        Some(false) => "không cắm điện",
                        None => "—",
                    }
                )),
            }
        }
    } else {
        lines.push(format!(
            "- Nguồn/pin: — ({})",
            snapshot.power.reason.as_deref().unwrap_or("không rõ lý do")
        ));
    }

    if snapshot.services.available {
        for service in &snapshot.services.services {
            let state = match (service.active, service.state.as_deref()) {
                (Some(true), Some(state)) => format!("đang chạy ({state})"),
                (Some(false), Some(state)) => format!("KHÔNG chạy ({state})"),
                _ => "— (unit không tồn tại)".to_owned(),
            };
            lines.push(format!("- Dịch vụ {}: {state}", service.name));
        }
    } else {
        lines.push(format!(
            "- Dịch vụ: — ({})",
            snapshot
                .services
                .reason
                .as_deref()
                .unwrap_or("không rõ lý do")
        ));
    }

    lines.join("\n")
}

fn format_opt(value: Option<f64>, unit: &str) -> String {
    match value {
        Some(value) => format!("{value:.1}{unit}"),
        None => "—".to_owned(),
    }
}

fn format_number(value: f64) -> String {
    if value.abs() >= 1_048_576.0 {
        format!("{:.1}M", value / 1_048_576.0)
    } else if value.abs() >= 1024.0 {
        format!("{:.1}K", value / 1024.0)
    } else {
        format!("{value:.0}")
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use bean_tools::WorkspaceFs;
    use bean_tools::error::ToolError;
    use bean_types::SessionId;
    use std::sync::RwLock;
    use std::sync::atomic::AtomicBool;
    use tokio_util::sync::CancellationToken;

    /// Workspace giả — tool này không chạm file.
    #[derive(Debug)]
    struct Fs;

    impl WorkspaceFs for Fs {
        fn root(&self) -> &std::path::Path {
            std::path::Path::new(".")
        }

        fn resolve(&self, rel: &str) -> Result<std::path::PathBuf, ToolError> {
            Ok(std::path::PathBuf::from(rel))
        }

        fn read_text(&self, rel: &str) -> Result<String, ToolError> {
            Err(ToolError::NotFound(rel.to_string()))
        }

        fn read_range(&self, _rel: &str, _offset: u64, _limit: u64) -> Result<Vec<u8>, ToolError> {
            Ok(Vec::new())
        }

        fn write_text(&self, _rel: &str, _text: &str) -> Result<(), ToolError> {
            Err(ToolError::InvalidData(
                "hardware_status không được ghi file".into(),
            ))
        }

        fn edit_unique(&self, _rel: &str, _old: &str, _new: &str) -> Result<(), ToolError> {
            Err(ToolError::InvalidData(
                "hardware_status không được sửa file".into(),
            ))
        }

        fn list_dir(&self, _rel: &str) -> Result<Vec<bean_tools::DirEntryInfo>, ToolError> {
            Ok(Vec::new())
        }

        fn glob(&self, _pattern: &str, _limit: usize) -> Result<Vec<String>, ToolError> {
            Ok(Vec::new())
        }

        fn grep(
            &self,
            _pattern: &str,
            _rel: Option<&str>,
            _limit: usize,
        ) -> Result<Vec<bean_tools::GrepMatch>, ToolError> {
            Ok(Vec::new())
        }
    }

    fn ctx() -> bean_tools::ToolCtx {
        bean_tools::ToolCtx::for_project(
            Arc::new(Fs),
            SessionId::new(1),
            CancellationToken::new(),
            Arc::new(AtomicBool::new(false)),
        )
    }

    /// Stub nguồn — DIP: test không cần sampler thật.
    struct StubSource(Option<HwSnapshot>);

    #[async_trait::async_trait]
    impl HardwareSource for StubSource {
        async fn latest(&self) -> Option<HwSnapshot> {
            self.0.clone()
        }
    }

    #[test]
    fn spec_is_safe_tagged_and_rejects_unknown_params() {
        let tool = hardware_status(Arc::new(StubSource(None)));
        let spec = tool.spec();
        assert_eq!(spec.name, "hardware_status");
        assert_eq!(tool.risk(&serde_json::json!({})), Risk::Safe);
        assert_eq!(
            tool.risk(&serde_json::json!({"độ": 1})),
            Risk::Safe,
            "risk không phụ thuộc args"
        );

        // Tham số thừa phải bị từ chối.
        let result: Result<HardwareStatusParams, _> =
            serde_json::from_value(serde_json::json!({"làm": "gì đó"}));
        assert!(
            result.is_err(),
            "deny_unknown_fields phải chặn tham số thừa"
        );
        let empty: Result<HardwareStatusParams, _> = serde_json::from_value(serde_json::json!({}));
        assert!(empty.is_ok());
    }

    #[test]
    fn tools_registry_has_exactly_one_readonly_tool() {
        let tools = tools(Arc::new(StubSource(None)));
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].spec().name, "hardware_status");
        assert_eq!(tools[0].risk(&serde_json::json!({})), Risk::Safe);
    }

    #[tokio::test]
    async fn composite_without_sources_returns_none() {
        let source = CompositeSource::new(None, None);
        assert!(source.latest().await.is_none());
    }

    #[tokio::test]
    async fn composite_reads_memory_handle() {
        let snapshot = HwSnapshot {
            taken_at: "2026-12-21T00:00:00Z".to_owned(),
            hostname: Some("mem".to_owned()),
            ..HwSnapshot::default()
        };
        let handle: HardwareHandle = Arc::new(RwLock::new(Some(snapshot)));
        let source = CompositeSource::new(Some(handle), None);
        let got = source.latest().await.expect("handle có mẫu");
        assert_eq!(got.hostname.as_deref(), Some("mem"));
    }

    #[test]
    fn render_shows_dash_with_reason_when_unavailable() {
        let snapshot = HwSnapshot::all_unavailable(
            "2026-12-16T00:00:00Z".to_owned(),
            "container không expose",
        );
        let text = render(&snapshot);
        assert!(text.contains("container không expose"));
        assert!(text.contains("—"), "unavailable hiện gạch ngang");
        assert!(!text.contains("0.0%"), "không bao giờ 0 giả");
    }

    #[test]
    fn render_includes_values_and_never_leaks_raw_output() {
        use crate::types::{CpuStatus, MemoryStatus};
        let snapshot = HwSnapshot {
            taken_at: "2026-12-16T00:00:00Z".to_owned(),
            hostname: Some("instabox".to_owned()),
            cpu: CpuStatus {
                available: true,
                load_pct: Some(42.5),
                temp_c: Some(78.0),
                ..CpuStatus::default()
            },
            memory: MemoryStatus {
                available: true,
                used_pct: Some(61.0),
                ..MemoryStatus::default()
            },
            ..HwSnapshot::default()
        };
        let text = render(&snapshot);
        assert!(text.contains("42.5%"));
        assert!(text.contains("78.0°C"));
        assert!(text.contains("instabox"));
        assert!(!text.contains("smartctl"), "không output thô");
    }

    #[tokio::test]
    async fn call_reports_missing_sample_message() {
        let tool = hardware_status(Arc::new(StubSource(None)));
        let out = tool.call(&ctx(), serde_json::json!({})).await.unwrap();
        assert!(out.contains("Chưa có mẫu đo"));
    }

    #[tokio::test]
    async fn call_renders_snapshot_from_source() {
        use crate::types::{CpuStatus, MemoryStatus};
        let snapshot = HwSnapshot {
            taken_at: "2026-12-16T00:00:00Z".to_owned(),
            hostname: Some("h".to_owned()),
            cpu: CpuStatus {
                available: true,
                load_pct: Some(10.0),
                ..CpuStatus::default()
            },
            memory: MemoryStatus {
                available: true,
                used_pct: Some(20.0),
                ..MemoryStatus::default()
            },
            ..HwSnapshot::default()
        };
        let tool = hardware_status(Arc::new(StubSource(Some(snapshot))));
        let out = tool.call(&ctx(), serde_json::json!({})).await.unwrap();
        assert!(out.contains("10.0%"));
        assert!(out.contains("20.0%"));
    }
}
