//! GPU qua `nvidia-smi` — NẾU có (argv cố định, CSV parse như dữ liệu không tin cậy).

use tokio_util::sync::CancellationToken;

use crate::external::{self, FAST_TIMEOUT};
use crate::types::{GpuInfo, GpuStatus, sanitize_label};

/// Truy vấn cố định: chỉ 6 trường cần cho monitor (không cho phép tuỳ biến
/// từ cấu hình — tránh dính chuỗi lạ vào argv).
const QUERY_ARGS: [&str; 2] = [
    "--query-gpu=index,name,temperature.gpu,utilization.gpu,memory.used,memory.total",
    "--format=csv,noheader,nounits",
];

/// Đo GPU. Máy không có GPU NVIDIA ⇒ `unavailable` kèm lý do, không 0 giả.
pub async fn collect(cancel: &CancellationToken) -> GpuStatus {
    let outcome = external::run_argv(
        &["nvidia-smi", QUERY_ARGS[0], QUERY_ARGS[1]],
        FAST_TIMEOUT,
        cancel,
    )
    .await;
    if let Some(reason) = outcome.unavailable_reason("nvidia-smi") {
        return GpuStatus {
            available: false,
            reason: Some(reason),
            gpus: Vec::new(),
        };
    }
    let gpus = parse_csv(&outcome.stdout);
    if gpus.is_empty() {
        return GpuStatus {
            available: false,
            reason: Some("nvidia-smi không trả dòng dữ liệu nào".to_owned()),
            gpus: Vec::new(),
        };
    }
    GpuStatus {
        available: true,
        reason: None,
        gpus,
    }
}

/// Parse CSV `noheader,nounits`: `0, NVIDIA GeForce RTX 3090, 55, 12, 1024, 24576`.
#[must_use]
pub fn parse_csv(text: &str) -> Vec<GpuInfo> {
    let mut gpus = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split(',').map(str::trim).collect();
        if fields.len() < 6 {
            continue;
        }
        let Ok(index) = fields[0].parse::<u32>() else {
            continue;
        };
        // nvidia-smi trả "N/A" khi không đọc được tên: giữ dòng, đổi tên thành
        // "GPU <index>" — không đưa chuỗi N/A vào snapshot.
        let raw_name = fields[1].trim();
        let name = if raw_name.eq_ignore_ascii_case("n/a") {
            format!("GPU {index}")
        } else {
            sanitize_label(raw_name, 64)
        };
        if name.is_empty() {
            continue;
        }
        gpus.push(GpuInfo {
            index,
            name,
            temp_c: parse_number(fields[2], 0.0, 200.0),
            util_pct: parse_number(fields[3], 0.0, 100.0),
            mem_used_mb: parse_number(fields[4], 0.0, 10_000_000.0),
            mem_total_mb: parse_number(fields[5], 0.0, 10_000_000.0),
        });
    }
    gpus
}

/// Số hợp lệ trong khoảng; `N/A`/rác ⇒ `None`.
fn parse_number(field: &str, min: f64, max: f64) -> Option<f64> {
    let value: f64 = field.trim().parse().ok()?;
    (value.is_finite() && value >= min && value <= max).then_some(value)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn parse_csv_fixture() {
        let text = "0, NVIDIA GeForce RTX 3090, 55, 12, 1024, 24576\n1, N/A, N/A, N/A, N/A, N/A\nrác\n3, [N/A], 60, 0, 0, 8192\n";
        let gpus = parse_csv(text);
        assert_eq!(gpus.len(), 3);
        assert_eq!(gpus[0].name, "NVIDIA GeForce RTX 3090");
        assert_eq!(gpus[0].temp_c, Some(55.0));
        assert_eq!(gpus[0].util_pct, Some(12.0));
        // Dòng "N/A" toàn bộ: tên N/A thay bằng "GPU 1", dòng vẫn giữ.
        assert!(gpus.iter().all(|gpu| gpu.name != "N/A"));
        assert_eq!(gpus[1].name, "GPU 1");
        // `[N/A]` parse fail ⇒ các trường None nhưng dòng vẫn giữ.
        assert_eq!(gpus[2].temp_c, Some(60.0));
        assert_eq!(gpus[2].mem_total_mb, Some(8192.0));
    }

    #[test]
    fn parse_empty_and_garbage() {
        assert!(parse_csv("").is_empty());
        assert!(parse_csv("không phải csv").is_empty());
        assert!(parse_csv("a,b,c,d,e\n").is_empty());
        assert!(parse_csv("-1, x, 1, 1, 1, 1\n").is_empty());
    }

    #[test]
    fn out_of_range_values_rejected() {
        assert_eq!(
            parse_number("999", 0.0, 200.0),
            None,
            "nhiệt độ vô lý → None"
        );
        assert_eq!(parse_number("N/A", 0.0, 200.0), None);
        assert_eq!(parse_number("55.5", 0.0, 200.0), Some(55.5));
    }
}
