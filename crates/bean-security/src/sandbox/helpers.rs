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

// ---------------------------------------------------------------------------
// Đọc stdout/stderr có trần RAM (OOM 2026-12-27)
// ---------------------------------------------------------------------------
//
// `Child::wait_with_output()` hút **toàn bộ** output vào RAM trước khi caller mới
// cắt ở `MAX_STREAM_CHARS`. Một lệnh in vô hạn (`yes`, log lỗi lặp, dump dữ
// liệu…) chạy trong timeout 60s có thể ghi hàng GB vào RAM của tiến trình Bean
// — và tool result chỉ được ghi DB **sau** khi lệnh kết thúc, nên OOM xảy ra
// khi lịch sử chưa kịp ghi gì. Trần buffer dưới đây chặn sớm ở tầng đọc pipe.

/// Trần byte mỗi buffer stream giữ trong RAM — bỏ đầu giữ đuôi (cùng chuẩn
/// `MAX_STREAM_BYTES` của `shell_bg`). Khác `MAX_STREAM_CHARS`: trần ký tự
/// output cho model, còn đây là trần RAM của tiến trình.
pub(super) const MAX_STREAM_BUFFER_BYTES: usize = 256 * 1024;

/// Bộ đệm stream có trần: giữ **đuôi** `MAX_STREAM_BUFFER_BYTES` byte, đếm số
/// byte đã bỏ đầu để ghi chú cho người đọc.
#[derive(Default)]
pub(super) struct BoundedTail {
    bytes: Vec<u8>,
    dropped_head: u64,
}

impl BoundedTail {
    fn push(&mut self, chunk: &[u8]) {
        self.bytes.extend_from_slice(chunk);
        if self.bytes.len() > MAX_STREAM_BUFFER_BYTES {
            let excess = self.bytes.len() - MAX_STREAM_BUFFER_BYTES;
            self.bytes.drain(..excess);
            self.dropped_head += u64::try_from(excess).unwrap_or(u64::MAX);
        }
    }

    /// `true` khi stream chưa nhận byte nào (kể cả đã bị bỏ đầu).
    pub(super) fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Dựng chuỗi output: ghi chú phần đã bỏ đầu (nếu có), rồi text lossy.
    pub(super) fn into_text(self) -> String {
        let text = String::from_utf8_lossy(&self.bytes).into_owned();
        if self.dropped_head > 0 {
            format!(
                "[đã bỏ {} byte đầu — buffer giữ đuôi {} KB]\n{text}",
                self.dropped_head,
                MAX_STREAM_BUFFER_BYTES / 1024
            )
        } else {
            text
        }
    }
}

async fn drain_pipe<R: tokio::io::AsyncRead + Unpin>(
    mut pipe: R,
    mut tail: BoundedTail,
) -> BoundedTail {
    use tokio::io::AsyncReadExt;
    let mut chunk = [0u8; 8192];
    loop {
        match pipe.read(&mut chunk).await {
            Ok(0) | Err(_) => return tail,
            Ok(n) => tail.push(&chunk[..n]),
        }
    }
}

/// Thay cho `Child::wait_with_output()`: đọc stdout/stderr **theo chunk** vào
/// buffer có trần [`MAX_STREAM_BUFFER_BYTES`] (giữ đuôi) để lệnh in vô hạn
/// không phình RAM. Khi future bị huỷ (timeout/cancel), `kill_on_drop` giết
/// tiến trình con ⇒ pipe đóng ⇒ task đọc tự kết thúc (buffer đã có trần).
pub(super) async fn wait_with_capped_output(
    mut child: tokio::process::Child,
) -> Result<CappedOutput, std::io::Error> {
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_task =
        stdout_pipe.map(|pipe| tokio::spawn(drain_pipe(pipe, BoundedTail::default())));
    let stderr_task =
        stderr_pipe.map(|pipe| tokio::spawn(drain_pipe(pipe, BoundedTail::default())));
    let status = child.wait().await?;
    Ok(CappedOutput {
        status,
        stdout: join_tail(stdout_task).await,
        stderr: join_tail(stderr_task).await,
    })
}

async fn join_tail(task: Option<tokio::task::JoinHandle<BoundedTail>>) -> BoundedTail {
    match task {
        Some(task) => task.await.unwrap_or_default(),
        None => BoundedTail::default(),
    }
}

/// Kết quả chạy tiến trình với buffer có trần.
pub(super) struct CappedOutput {
    pub status: std::process::ExitStatus,
    pub stdout: BoundedTail,
    pub stderr: BoundedTail,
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
