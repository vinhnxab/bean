//! Parser các file `/proc` — thuần text, test được bằng fixture.
//!
//! Mọi đầu vào là **dữ liệu không tin cậy**: dòng lỗi/cắt cụt/rỗng/ký tự lạ ⇒
//! bỏ qua hoặc trả `None`/`unavailable`, không panic, không số âm (bộ đếm
//! wrap/giảm bị chặn ở đây — %CPU/I-O tính ở caller từ delta).

use serde::{Deserialize, Serialize};

use crate::types::{LoadAverage, sanitize_ident};

/// Jiffies tích luỹ của một CPU (tổng + bộ phận busy) — dùng tính % giữa hai mẫu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CpuTimes {
    /// user+nice+system+irq+softirq+steal.
    pub busy: f64,
    /// busy + idle + iowait (mẫu số của %).
    pub total: f64,
}

/// Kết quả parse `/proc/stat` (một mẫu).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatSample {
    /// Dòng `cpu ` (tổng).
    pub total: Option<CpuTimes>,
    /// Dòng `cpu0`, `cpu1`, ... theo thứ tự file.
    pub cores: Vec<CpuTimes>,
}

/// Parse `/proc/stat` — trả `None` cho từng dòng khi không đọc được.
#[must_use]
pub fn parse_stat(text: &str) -> StatSample {
    let mut sample = StatSample::default();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let label = parts.next().unwrap_or_default();
        if label == "cpu" {
            sample.total = parse_cpu_times(&mut parts);
        } else if let Some(suffix) = label.strip_prefix("cpu")
            && suffix.chars().all(|c| c.is_ascii_digit())
            && !suffix.is_empty()
            && let Some(times) = parse_cpu_times(&mut parts)
        {
            sample.cores.push(times);
        }
    }
    sample
}

/// Jiffies từ các trường đầu (user nice system idle iowait irq softirq [steal]).
fn parse_cpu_times<'a>(parts: &mut impl Iterator<Item = &'a str>) -> Option<CpuTimes> {
    let vals: Vec<f64> = parts
        .filter_map(|token| token.parse::<f64>().ok())
        .collect();
    if vals.len() < 4 {
        return None;
    }
    let user = *vals.first().unwrap_or(&0.0);
    let nice = vals.get(1).copied().unwrap_or(0.0);
    let system = vals.get(2).copied().unwrap_or(0.0);
    let idle = vals.get(3).copied().unwrap_or(0.0);
    let iowait = vals.get(4).copied().unwrap_or(0.0);
    let irq = vals.get(5).copied().unwrap_or(0.0);
    let softirq = vals.get(6).copied().unwrap_or(0.0);
    let steal = vals.get(7).copied().unwrap_or(0.0);
    let busy = user + nice + system + irq + softirq + steal;
    Some(CpuTimes {
        busy,
        total: busy + idle + iowait,
    })
}

/// %CPU từ hai mẫu. `None` khi bộ đếm wrap/giảm hoặc mẫu số <= 0 (không bao giờ
/// ra số âm — mục 6 test bắt buộc).
#[must_use]
pub fn cpu_pct(prev: CpuTimes, cur: CpuTimes) -> Option<f64> {
    if cur.total <= prev.total {
        return None;
    }
    let delta_busy = cur.busy - prev.busy;
    let delta_total = cur.total - prev.total;
    if delta_busy < 0.0 || delta_total <= 0.0 {
        return None;
    }
    Some((delta_busy / delta_total * 100.0).clamp(0.0, 100.0))
}

/// Giá trị từ `/proc/meminfo` (kB).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct MemInfo {
    /// `MemTotal`.
    pub total_kb: u64,
    /// `MemAvailable` (fallback `MemFree`).
    pub available_kb: u64,
    /// `SwapTotal` (0 khi không có swap).
    pub swap_total_kb: u64,
    /// `SwapFree`.
    pub swap_free_kb: u64,
}

/// Parse `/proc/meminfo`. Trả `None` khi thiếu `MemTotal` hoặc `MemAvailable`.
#[must_use]
pub fn parse_meminfo(text: &str) -> Option<MemInfo> {
    let mut info = MemInfo::default();
    let mut saw_total = false;
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let value = rest.split_whitespace().next().unwrap_or_default();
        let value: u64 = match value.parse() {
            Ok(parsed) => parsed,
            Err(_) => continue,
        };
        match key.trim() {
            "MemTotal" => {
                info.total_kb = value;
                saw_total = true;
            }
            "MemAvailable" => info.available_kb = value,
            "MemFree" if info.available_kb == 0 => info.available_kb = value,
            "SwapTotal" => info.swap_total_kb = value,
            "SwapFree" => info.swap_free_kb = value,
            _ => {}
        }
    }
    if !saw_total {
        return None;
    }
    Some(info)
}

/// %dùng từ tổng + khả dụng; `None` khi total == 0 (chặn chia 0, không NaN).
#[must_use]
pub fn used_pct(total_kb: u64, available_kb: u64) -> Option<f64> {
    if total_kb == 0 || available_kb > total_kb {
        return None;
    }
    Some(((total_kb - available_kb) as f64 / total_kb as f64 * 100.0).clamp(0.0, 100.0))
}

/// Bộ đếm I/O một block device từ `/proc/diskstats` (sector 512 bytes).
#[derive(Debug, Clone, PartialEq)]
pub struct DiskIo {
    /// Tên device, ví dụ `sda1`.
    pub name: String,
    /// Tổng sector đã đọc.
    pub sectors_read: u64,
    /// Tổng sector đã ghi.
    pub sectors_written: u64,
}

/// Parse `/proc/diskstats` — bỏ qua dòng lỗi.
#[must_use]
pub fn parse_diskstats(text: &str) -> Vec<DiskIo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 10 {
            continue;
        }
        let name = sanitize_ident(fields[2], 32);
        if name.is_empty() {
            continue;
        }
        let (Ok(sectors_read), Ok(sectors_written)) =
            (fields[5].parse::<u64>(), fields[9].parse::<u64>())
        else {
            continue;
        };
        out.push(DiskIo {
            name,
            sectors_read,
            sectors_written,
        });
    }
    out
}

/// Bộ đếm một interface từ `/proc/net/dev`.
#[derive(Debug, Clone, PartialEq)]
pub struct NetDev {
    /// Tên interface.
    pub name: String,
    /// Tổng bytes nhận.
    pub rx_bytes: u64,
    /// Tổng bytes gửi.
    pub tx_bytes: u64,
    /// Tổng lỗi nhận.
    pub rx_errors: u64,
    /// Tổng lỗi gửi.
    pub tx_errors: u64,
    /// Tổng drop nhận.
    pub rx_dropped: u64,
    /// Tổng drop gửi.
    pub tx_dropped: u64,
}

/// Parse `/proc/net/dev`. Dòng header và interface lạ bị bỏ qua.
#[must_use]
pub fn parse_net_dev(text: &str) -> Vec<NetDev> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((name, counters)) = line.split_once(':') else {
            continue;
        };
        let name = sanitize_ident(name, 32);
        if name.is_empty() {
            continue;
        }
        let fields: Vec<u64> = counters
            .split_whitespace()
            .filter_map(|token| token.parse().ok())
            .collect();
        if fields.len() < 12 {
            continue;
        }
        out.push(NetDev {
            name,
            rx_bytes: fields[0],
            tx_bytes: fields[8],
            rx_errors: fields[2],
            tx_errors: fields[10],
            rx_dropped: fields[3],
            tx_dropped: fields[11],
        });
    }
    out
}

/// Parse `/proc/loadavg` — 3 số đầu.
#[must_use]
pub fn parse_loadavg(text: &str) -> Option<LoadAverage> {
    let mut parts = text.split_whitespace();
    let one = parts.next()?.parse().ok()?;
    let five = parts.next()?.parse().ok()?;
    let fifteen = parts.next()?.parse().ok()?;
    Some(LoadAverage { one, five, fifteen })
}

/// Xung nhịp cao nhất từ `/proc/cpuinfo` (cột `cpu MHz`, MHz). `None` khi
/// không có cột này (máy ARM thường vậy).
#[must_use]
pub fn parse_max_freq_mhz(text: &str) -> Option<f64> {
    let mut max: Option<f64> = None;
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        if key.trim() != "cpu MHz" {
            continue;
        }
        if let Ok(value) = rest.trim().parse::<f64>()
            && value.is_finite()
            && max.is_none_or(|current| value > current)
        {
            max = Some(value);
        }
    }
    max
}

/// Tên máy từ `/proc/sys/kernel/hostname` — dòng đầu, đã sanitize.
#[must_use]
pub fn parse_hostname(text: &str) -> Option<String> {
    let first = text.lines().next()?;
    let name = sanitize_ident(first, 64);
    (!name.is_empty()).then_some(name)
}

/// Tốc độ từ delta bộ đếm (bytes/s). `None` khi wrap/giảm/dt <= 0 — không âm.
#[must_use]
pub fn rate_bps(prev: u64, cur: u64, dt_seconds: f64) -> Option<f64> {
    if cur < prev || dt_seconds <= 0.0 {
        return None;
    }
    Some((cur - prev) as f64 / dt_seconds)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    const STAT: &str = "cpu  100 0 100 600 0 0 0 0 0 0\ncpu0 50 0 50 300 0 0 0 0 0 0\ncpu1 50 0 50 300 0 0 0 0 0 0\nintr 123\n";
    const STAT2: &str = "cpu  200 0 100 620 0 0 0 0 0 0\ncpu0 80 0 60 300 0 0 0 0 0 0\ncpu1 120 0 40 320 0 0 0 0 0 0\n";

    #[test]
    fn stat_parse_two_samples_gives_cpu_pct() {
        let first = parse_stat(STAT);
        let second = parse_stat(STAT2);
        let total = cpu_pct(first.total.unwrap(), second.total.unwrap()).unwrap();
        // busy: 200→300 (+100), idle: 600→620 (+20) ⇒ 100/120 ≈ 83.3%
        assert!((total - 83.33).abs() < 0.5);
        let cores = second
            .cores
            .iter()
            .enumerate()
            .map(|(i, cur)| cpu_pct(first.cores[i], *cur))
            .collect::<Vec<_>>();
        assert_eq!(cores.len(), 2);
        assert!(cores.iter().all(|value| value.is_some()));
    }

    #[test]
    fn stat_garbage_and_empty_are_unavailable_not_panic() {
        assert!(parse_stat("").total.is_none());
        assert!(parse_stat("rác không parse được").total.is_none());
        assert!(parse_stat("cpu \n").total.is_none());
        assert!(parse_stat("cpu 1 2\n").total.is_none());
        assert!(parse_stat("cpu 1 2 3 4 5 6 7 8 9 🙂🙂\n").total.is_some());
    }

    #[test]
    fn cpu_pct_wrapped_or_reversed_counters_return_none() {
        let a = CpuTimes {
            busy: 500.0,
            total: 1000.0,
        };
        let b = CpuTimes {
            busy: 400.0,
            total: 900.0,
        };
        assert!(cpu_pct(a, b).is_none(), "giảm → None, không âm");
        assert!(cpu_pct(a, a).is_none(), "bằng nhau → None");
    }

    #[test]
    fn meminfo_parses_and_falls_back_to_memfree() {
        let info = parse_meminfo("MemTotal:       1000000 kB\nMemAvailable:    400000 kB\nSwapTotal:      500000 kB\nSwapFree:       250000 kB\nBogus: x\n").unwrap();
        assert_eq!(info.total_kb, 1_000_000);
        assert_eq!(info.available_kb, 400_000);
        assert_eq!(info.swap_free_kb, 250_000);
        assert_eq!(used_pct(info.total_kb, info.available_kb).unwrap(), 60.0);

        let fallback =
            parse_meminfo("MemTotal: 1000 kB\nMemFree: 100 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n")
                .unwrap();
        assert_eq!(fallback.available_kb, 100);
        // Không swap: swap_used_pct không sinh 0 giả — None.
        assert!(used_pct(fallback.swap_total_kb, fallback.swap_free_kb).is_none());
    }

    #[test]
    fn meminfo_without_total_is_none() {
        assert!(parse_meminfo("SwapTotal: 1 kB\n").is_none());
        assert!(parse_meminfo("").is_none());
    }

    #[test]
    fn diskstats_and_net_dev_parse_fixture() {
        let disks = parse_diskstats(
            "   8       0 sda 100 0 1000 0 100 0 2000 0 0 0 0\n   8       1 sda1 90 0 900 0 95 0 1900 0 0 0 0\ndòng lỗi không đủ trường\n",
        );
        assert_eq!(disks.len(), 2);
        assert_eq!(disks[0].name, "sda");
        assert_eq!(disks[0].sectors_read, 1000);
        assert_eq!(disks[1].sectors_written, 1900);

        let net = parse_net_dev(
            "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n  eth0: 1000 10 2 3 0 0 0 0  2000 20 4 5 0 0 0 0\n",
        );
        assert_eq!(net.len(), 1);
        assert_eq!(net[0].name, "eth0");
        assert_eq!(net[0].rx_bytes, 1000);
        assert_eq!(net[0].tx_bytes, 2000);
        assert_eq!(net[0].rx_dropped, 3);
        assert_eq!(net[0].tx_dropped, 5);
    }

    #[test]
    fn net_dev_garbage_is_skipped() {
        assert!(parse_net_dev("").is_empty());
        assert!(parse_net_dev("eth0 không có dấu hai chấm").is_empty());
        assert!(parse_net_dev("eth0: 1 2 3\n").is_empty());
    }

    #[test]
    fn loadavg_freq_hostname_parse() {
        let load = parse_loadavg("0.52 0.58 0.59 1/1234 5678").unwrap();
        assert_eq!(load.one, 0.52);
        assert_eq!(load.fifteen, 0.59);
        assert!(parse_loadavg("không phải số").is_none());
        assert_eq!(
            parse_max_freq_mhz("cpu MHz\t\t: 3400.000\ncpu MHz\t\t: 1800.000\n"),
            Some(3400.0)
        );
        assert_eq!(parse_max_freq_mhz("nope\n"), None);
        assert_eq!(parse_hostname("instabox\n").as_deref(), Some("instabox"));
        assert_eq!(parse_hostname("\n"), None);
    }

    #[test]
    fn rate_bps_guards_wrap_and_zero_dt() {
        assert_eq!(rate_bps(100, 200, 2.0), Some(50.0));
        assert!(rate_bps(200, 100, 2.0).is_none());
        assert!(rate_bps(100, 200, 0.0).is_none());
    }
}
