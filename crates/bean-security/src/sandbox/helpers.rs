//! Utilities dùng chung: uid/gid, cắt stream, kill container.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::types::{MAX_STREAM_CHARS, SandboxError};

/// Bộ đếm tên container toàn **tiến trình** — nhiều `Sandbox` chạy song song trong
/// cùng process (test chạy song song) vẫn không trùng tên.
static CONTAINER_SEQ: AtomicU64 = AtomicU64::new(0);

/// Tên container kế tiếp (dùng cho kill khi timeout/huỷ) — duy nhất trong tiến trình.
pub(super) fn next_container_name() -> String {
    let n = CONTAINER_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("bean-sbx-{}-{n}", std::process::id())
}

/// uid:gid dùng cho `--user` của container: lấy từ `id -u`/`id -g` (một lần duy nhất),
/// ép non-root — nếu không tra được hoặc đang là root ⇒ `65534:65534` (nobody).
pub(super) fn current_uid_gid() -> String {
    static CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| {
            let id_of = |flag: &str| -> Option<String> {
                let out = std::process::Command::new("id").arg(flag).output().ok()?;
                if !out.status.success() {
                    return None;
                }
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                // Ép non-root: root không bao giờ được dùng cho container sandbox.
                if s.is_empty() || s == "0" {
                    None
                } else {
                    Some(s)
                }
            };
            match (id_of("-u"), id_of("-g")) {
                (Some(u), Some(g)) => format!("{u}:{g}"),
                _ => "65534:65534".to_string(),
            }
        })
        .clone()
}

/// Cắt một stream (stdout/stderr) ở `MAX_STREAM_CHARS` ký tự, đúng ranh giới UTF-8.
pub(super) fn cap_stream(s: String) -> String {
    match bean_tools::truncate_chars(&s, MAX_STREAM_CHARS) {
        Some((kept, cut)) => format!("{kept}\n[đã cắt {cut} ký tự — xem thêm ở lượt sau]"),
        None => s,
    }
}

/// Kill một container theo tên — best effort (docker có thể không có daemon/container
/// đã thoát); luôn trả về để caller không treo.
pub async fn kill_container(name: &str) {
    let res = tokio::process::Command::new("docker")
        .arg("kill")
        .arg(name)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .status()
        .await;
    if let Err(err) = res {
        tracing::warn!("không kill được container {name}: {err}");
    }
}

/// Guard: kill container khi bị drop mà chưa disarm — chống container mồ côi khi
/// agent loop timeout/huỷ (kill_on_drop chỉ kill được docker **client**, container
/// vẫn sống dưới daemon).
pub(super) struct KillContainerGuard {
    pub(super) name: String,
    pub(super) armed: bool,
}

impl Drop for KillContainerGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let name = self.name.clone();
        // Tách thread để không block runtime khi drop (docker kill ~chục ms).
        std::thread::spawn(move || {
            let _ = std::process::Command::new("docker")
                .arg("kill")
                .arg(&name)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        });
    }
}

/// Spawn argv, thử lại khi `ETXTBSY` (os error 26).
///
/// `run_host_argv` exec **trực tiếp** chương trình do người dùng cấu hình — kể cả
/// script vừa được ghi ra đĩa (scanner test tự dựng, scanner vừa được cập nhật).
/// Exec một file đúng lúc nó còn có fd mở để ghi ở đâu đó trên hệ thống bị
/// kernel từ chối với ETXTBSY; lỗi là tạm thời (đã tái hiện ~1/20 lần khi test
/// song song, chạy lại luôn pass — known-issues "CI flake Text file busy").
/// Retry có trần chặt (≤ 70ms) nên không ăn mòn timeout của lệnh.
pub(super) async fn spawn_with_busy_retry(
    mut command: tokio::process::Command,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<tokio::process::Child, SandboxError> {
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    const MAX_ATTEMPTS: u32 = 3;
    let mut backoff = Duration::from_millis(10);
    let mut attempt = 1;
    loop {
        match command.spawn() {
            Ok(child) => return Ok(child),
            Err(error)
                if error.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && attempt < MAX_ATTEMPTS =>
            {
                attempt += 1;
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Err(SandboxError::Cancelled),
                    _ = tokio::time::sleep(backoff) => backoff *= 2,
                }
            }
            Err(error) => {
                return Err(SandboxError::Launch(format!(
                    "không khởi động được scanner: {error}"
                )));
            }
        }
    }
}

/// Chọn shell cho chế độ host theo nền tảng (D22.1):
///
/// * Unix (Linux/macOS): `sh -c <command>` — POSIX shell luôn có mặt.
/// * Windows: `cmd /C <command>` — `cmd.exe` luôn có mặt và truyền exit code của
///   lệnh cuối ra đúng; Windows PowerShell 5.1 (`-Command`) thường trả 0 dù lệnh
///   con thất bại, làm `run_shell` báo lỗi sai cho model.
pub fn host_shell_args(command: &str) -> (&'static str, Vec<String>) {
    #[cfg(windows)]
    {
        ("cmd", vec!["/C".to_string(), command.to_string()])
    }
    #[cfg(not(windows))]
    {
        ("sh", vec!["-c".to_string(), command.to_string()])
    }
}
