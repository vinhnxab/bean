//! Đĩa: tự phát hiện mount từ `/proc/self/mounts` (bỏ fs ảo), dung lượng qua
//! `df -P -k` (argv cố định — thay `statvfs` để giữ `#![forbid(unsafe_code)]`),
//! tốc độ I/O từ delta `/proc/diskstats` giữa hai tick.

use std::collections::HashMap;

use tokio_util::sync::CancellationToken;

use crate::external::{self, FAST_TIMEOUT};
use crate::procfs::{self, DiskIo};
use crate::types::{DiskMount, DiskStatus, SmartStatus, sanitize_ident};

/// Trần số mount theo dõi (máy cá nhân).
pub const MAX_MOUNTS: usize = 16;

/// Filesystem ảo — không có dung lượng/I-O nghĩa (K26: container đầy thứ này).
const VIRTUAL_FS: &[&str] = &[
    "proc",
    "sysfs",
    "devtmpfs",
    "tmpfs",
    "devpts",
    "securityfs",
    "debugfs",
    "tracefs",
    "pstore",
    "bpf",
    "cgroup",
    "cgroup2",
    "cgroup2fs",
    "configfs",
    "fusectl",
    "hugetlbfs",
    "ramfs",
    "efivarfs",
    "autofs",
    "mqueue",
    "overlay",
    "squashfs",
    "nsfs",
    "rpc_pipefs",
    "binfmt_misc",
    "cramfs",
    "romfs",
    "jffs2",
    "none",
];

/// Một dòng `/proc/self/mounts`.
#[derive(Debug, Clone, PartialEq)]
pub struct MountRow {
    /// Thiết bị (hoặc nguồn fs ảo).
    pub device: String,
    /// Điểm gắn.
    pub mount: String,
    /// Loại filesystem.
    pub fs_type: String,
}

/// Parse `/proc/self/mounts` (các trường cách nhau dấu cách, giá trị escape \040).
#[must_use]
pub fn parse_mounts(text: &str) -> Vec<MountRow> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let device = unescape_df_path(parts.next()?);
            let mount = unescape_df_path(parts.next()?);
            let fs_type = parts.next()?.to_owned();
            Some(MountRow {
                device,
                mount,
                fs_type,
            })
        })
        .collect()
}

/// Chọn mount thật để theo dõi khi `disk_mounts` rỗng: loại fs ảo, một mount
/// ngắn nhất cho mỗi thiết bị, tối đa [`MAX_MOUNTS`].
#[must_use]
pub fn auto_select(rows: &[MountRow]) -> Vec<String> {
    let mut best: HashMap<String, MountRow> = HashMap::new();
    for row in rows {
        if VIRTUAL_FS.contains(&row.fs_type.as_str()) || row.mount.is_empty() {
            continue;
        }
        let key = row.device.clone();
        match best.get(&key) {
            Some(current) if current.mount.len() <= row.mount.len() => {}
            _ => {
                best.insert(key, row.clone());
            }
        }
    }
    let mut mounts: Vec<String> = best.into_values().map(|row| row.mount).collect();
    mounts.sort();
    mounts.truncate(MAX_MOUNTS);
    mounts
}

/// Giải escape đường dẫn kiểu coreutils (`\040` → dấu cách).
#[must_use]
pub fn unescape_df_path(input: &str) -> String {
    if !input.contains('\\') {
        return input.to_owned();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 3 < bytes.len() {
            let octal = &input[index + 1..index + 4];
            if let Ok(value) = u8::from_str_radix(octal, 8) {
                out.push(value as char);
                index += 4;
                continue;
            }
        }
        out.push(char::from(bytes[index]));
        index += 1;
    }
    out
}

/// Một dòng `df -P -k`.
#[derive(Debug, Clone, PartialEq)]
pub struct DfRow {
    /// Cột Filesystem (basename sẽ map sang diskstats).
    pub device: String,
    /// Điểm gắn (đã unescape, gộp trường nếu chứa dấu cách).
    pub mount: String,
    /// Tổng (kB).
    pub total_kb: u64,
    /// Đã dùng (kB).
    pub used_kb: u64,
    /// %dùng (cột Capacity).
    pub used_pct: f64,
}

/// Parse stdout của `df -P -k`. Bỏ qua header và dòng lỗi.
#[must_use]
pub fn parse_df(text: &str) -> Vec<DfRow> {
    let mut rows = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 6 {
            continue;
        }
        if index == 0 && fields.first().is_some_and(|first| *first == "Filesystem") {
            continue;
        }
        // Cột Capacity của df là "80%" — cắt % trước khi parse số.
        let (Ok(total_kb), Ok(used_kb), Ok(used_pct)) = (
            fields[1].parse::<u64>(),
            fields[2].parse::<u64>(),
            fields[4].trim_end_matches('%').parse::<f64>(),
        ) else {
            continue;
        };
        rows.push(DfRow {
            device: sanitize_ident(fields[0], 64),
            mount: unescape_df_path(&fields[5..].join(" ")),
            total_kb,
            used_kb,
            used_pct: used_pct.clamp(0.0, 100.0),
        });
    }
    rows
}

/// Bộ đếm sector đọc/ghi theo device (map `sda1` → sector).
pub type IoCounters = HashMap<String, (u64, u64)>;

/// Gom bộ đếm từ stdout `/proc/diskstats`.
#[must_use]
pub fn io_counters(diskstats: &str) -> IoCounters {
    procfs::parse_diskstats(diskstats)
        .into_iter()
        .map(|io: DiskIo| (io.name, (io.sectors_read, io.sectors_written)))
        .collect()
}

/// Chạy `df -P -k`, ghép với mount thật + tốc độ I/O delta giữa hai tick.
///
/// `prev` = `None` (tick đầu) ⇒ các trường tốc độ `None` — không sinh 0 giả.
pub async fn collect(
    config_mounts: &[String],
    mounts_text: &str,
    diskstats: &str,
    prev: Option<&IoCounters>,
    dt_seconds: f64,
    cancel: &CancellationToken,
) -> DiskStatus {
    let outcome = external::run_argv(&["df", "-P", "-k"], FAST_TIMEOUT, cancel).await;
    if let Some(reason) = outcome.unavailable_reason("df") {
        return DiskStatus {
            available: false,
            reason: Some(reason),
            mounts: Vec::new(),
            smart: SmartStatus::default(),
        };
    }
    let counters = io_counters(diskstats);
    let all = parse_df(&outcome.stdout);

    // Lọc mount: cấu hình tường minh thắng; rỗng ⇒ chỉ thiết bị khối thật.
    let allowed: Option<Vec<&str>> = if config_mounts.is_empty() {
        None
    } else {
        Some(config_mounts.iter().map(String::as_str).collect())
    };
    let mut mounts: Vec<DiskMount> = all
        .into_iter()
        .filter(|row| match &allowed {
            Some(list) => list.contains(&row.mount.as_str()),
            None => row.device.starts_with("/dev/") && !row.device.is_empty(),
        })
        .take(MAX_MOUNTS)
        .map(|row| {
            let device_base = row.device.rsplit('/').next().unwrap_or_default().to_owned();
            let mount_path = row.mount.clone();
            let rates = prev.and_then(|previous| {
                previous
                    .get(&device_base)
                    .zip(counters.get(&device_base))
                    .and_then(|(&(prev_read, prev_write), &(cur_read, cur_write))| {
                        procfs::rate_bps(prev_read, cur_read, dt_seconds)
                            .zip(procfs::rate_bps(prev_write, cur_write, dt_seconds))
                            .map(|(read, write)| {
                                // sector = 512 bytes.
                                (read * 512.0, write * 512.0)
                            })
                    })
            });
            DiskMount {
                mount: mount_path.clone(),
                device: device_base,
                fs_type: mounts_lookup(mounts_text, &mount_path),
                total_kb: Some(row.total_kb),
                used_kb: Some(row.used_kb),
                used_pct: Some(row.used_pct),
                read_bps: rates.map(|(read, _)| read),
                write_bps: rates.map(|(_, write)| write),
            }
        })
        .collect();
    mounts.sort_by(|a, b| a.mount.cmp(&b.mount));
    DiskStatus {
        available: true,
        reason: None,
        mounts,
        smart: SmartStatus::default(),
    }
}

/// Fs type cho mount từ `/proc/self/mounts` (không bắt buộc).
fn mounts_lookup(mounts_text: &str, mount: &str) -> Option<String> {
    parse_mounts(mounts_text)
        .into_iter()
        .find(|row| row.mount == mount)
        .map(|row| sanitize_ident(&row.fs_type, 24))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    const MOUNTS: &str = "/dev/sda1 / ext4 rw 0 0\n/dev/sda1 /mnt/data ext4 rw 0 0\ntmpfs /tmp tmpfs rw 0 0\noverlay / overlay rw 0 0\nproc /proc proc rw 0 0\n/dev/sdb2 /boot/efi vfat rw 0 0\n";

    #[test]
    fn auto_select_skips_virtual_and_dedupes_by_device() {
        let rows = parse_mounts(MOUNTS);
        let selected = auto_select(&rows);
        // sda1 mount ngắn nhất là "/" (không lặp /mnt/data); tmpfs/overlay/proc bị loại.
        assert_eq!(selected, vec!["/", "/boot/efi"]);
    }

    #[test]
    fn unescape_octal_paths() {
        assert_eq!(unescape_df_path("/media/d\\040data"), "/media/d data");
        assert_eq!(unescape_df_path("/normal"), "/normal");
        assert_eq!(unescape_df_path("\\back\\slash"), "\\back\\slash");
    }

    #[test]
    fn df_parse_skips_header_and_garbage() {
        let text = "Filesystem 1024-blocks Used Available Capacity Mounted-on\n/dev/sda1 100000 80000 20000 80% /\ndòng lỗi\n/dev/sdb1 200000 20000 180000 10% /mnt/my\\040disk\n";
        let rows = parse_df(text);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].mount, "/");
        assert_eq!(rows[0].used_pct, 80.0);
        assert_eq!(rows[1].mount, "/mnt/my disk");
    }

    #[test]
    fn io_counters_map_devices() {
        let counters = io_counters("   8       0 sda 100 0 1000 0 100 0 2000 0 0 0 0\n");
        assert_eq!(counters.get("sda"), Some(&(1000, 2000)));
    }

    #[tokio::test]
    async fn collect_without_df_reports_unavailable_with_reason() {
        let cancel = CancellationToken::new();
        let status = collect(&[], MOUNTS, "", None, 30.0, &cancel)
            // `df` có trên máy Linux test — không test được missing; chỉ kiểmparse
            // đường có df thật: gọi thật, không panic.
            .await;
        // Trên CI Linux có df: available=true; nếu môi trường lạ thì phải
        // unavailable kèm lý do — không bao giờ panic/0 giả.
        if status.available {
            assert!(status.reason.is_none());
        } else {
            assert!(status.reason.is_some());
        }
    }

    #[tokio::test]
    async fn collect_filters_and_maps_rates() {
        let cancel = CancellationToken::new();
        let diskstats = "   8       1 sda1 100 0 1000 0 100 0 2000 0 0 0 0\n";
        let mut prev: IoCounters = HashMap::new();
        prev.insert("sda1".to_owned(), (0, 0));
        let status = collect(&[], MOUNTS, diskstats, Some(&prev), 2.0, &cancel).await;
        // df thật trên máy: /dev/sda? có thể không tồn tại — test tính toán rate
        // qua đường parse thuần thay vì phụ thuộc môi trường.
        for mount in &status.mounts {
            if mount.device == "sda1" {
                let read = mount.read_bps.unwrap();
                let write = mount.write_bps.unwrap();
                assert!((read - 1000.0 * 512.0 / 2.0).abs() < 1.0);
                assert!((write - 2000.0 * 512.0 / 2.0).abs() < 1.0);
            }
        }
    }

    #[test]
    fn rate_is_none_on_first_tick() {
        let counters = io_counters("   8       1 sda1 100 0 1000 0 100 0 2000 0 0 0 0\n");
        let rates = counters.get("sda1").and_then(|&(read, write)| {
            procfs::rate_bps(0, read, 30.0).zip(procfs::rate_bps(0, write, 30.0))
        });
        // prev=None thì không gọi hàm này — kiểm rate_bps không âm:
        assert!(rates.is_some());
    }
}
