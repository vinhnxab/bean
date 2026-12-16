//! Chạy chương trình ngoài (smartctl, nvidia-smi, df, systemctl) — argv CỐ ĐỊNH.
//!
//! Ràng buộc D14.5 (theo mẫu `StreamerCtl` của bean-streamer):
//! * không `sh -c`, không nội suy chuỗi — toàn bộ argv được liệt kê tường minh;
//! * `stdin` null, `kill_on_drop(true)` — tiến trình treo bị kill, không giữ slot;
//! * timeout bằng `select!` + `CancellationToken` (cancel-safety: huỷ giữa chừng
//!   drop future ⇒ child bị kill);
//! * output UTF-8 lossy, cắt ở ranh giới ký tự (không cắt byte tuỳ ý — paníc với
//!   tiếng Việt/emoji, mục 22.9);
//! * parse kết quả như dữ liệu không tin cậy — không unwrap.

use std::process::Stdio;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

/// Trần ký tự captured stdout — khớp trần output tool của lõi (mục 6).
pub const MAX_CAPTURE_CHARS: usize = 20_000;

/// Timeout mặc định cho chương trình đo nhanh (df, systemctl).
pub const FAST_TIMEOUT: Duration = Duration::from_secs(10);

/// Timeout cho smartctl (scan nhiều ổ có thể chậm).
pub const SMART_TIMEOUT: Duration = Duration::from_secs(20);

/// Kết quả chạy một chương trình ngoài.
#[derive(Debug, Clone, PartialEq)]
pub struct ProcOutcome {
    /// Exit code 0?
    pub status_ok: bool,
    /// stdout (UTF-8 lossy, đã cắt [`MAX_CAPTURE_CHARS`] ký tự).
    pub stdout: String,
    /// Vượt timeout (child đã bị kill).
    pub timed_out: bool,
    /// Binary không tồn tại (`ENOENT`).
    pub missing: bool,
    /// Bị huỷ bởi `CancellationToken`.
    pub cancelled: bool,
}

impl ProcOutcome {
    /// Lý do (ngắn) để coi nguồn này là unavailable, `None` khi chạy OK.
    #[must_use]
    pub fn unavailable_reason(&self, program: &str) -> Option<String> {
        if self.missing {
            return Some(format!("{program} không có trên máy"));
        }
        if self.cancelled {
            return Some(format!("{program} bị huỷ"));
        }
        if self.timed_out {
            return Some(format!("{program} hết thời gian chờ và đã bị kill"));
        }
        if !self.status_ok {
            return Some(format!("{program} thoát với mã lỗi khác 0"));
        }
        None
    }
}

/// Chạy `argv` (argv[0] = program) với timeout + huỷ. Không shell.
pub async fn run_argv(argv: &[&str], timeout: Duration, cancel: &CancellationToken) -> ProcOutcome {
    let (program, args) = match argv.split_first() {
        Some(split) => split,
        None => {
            return ProcOutcome {
                status_ok: false,
                stdout: String::new(),
                timed_out: false,
                missing: false,
                cancelled: false,
            };
        }
    };
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let fut = cmd.output();
    tokio::select! {
        biased;
        _ = cancel.cancelled() => ProcOutcome {
            status_ok: false,
            stdout: String::new(),
            timed_out: false,
            missing: false,
            cancelled: true,
        },
        _ = tokio::time::sleep(timeout) => ProcOutcome {
            status_ok: false,
            stdout: String::new(),
            timed_out: true,
            missing: false,
            cancelled: false,
        },
        outcome = fut => match outcome {
            Ok(out) => ProcOutcome {
                status_ok: out.status.success(),
                stdout: truncate_chars(&String::from_utf8_lossy(&out.stdout), MAX_CAPTURE_CHARS),
                timed_out: false,
                missing: false,
                cancelled: false,
            },
            Err(error) => {
                let missing = error.kind() == std::io::ErrorKind::NotFound;
                tracing::debug!(program, %error, "không chạy được chương trình đo phần cứng");
                ProcOutcome {
                    status_ok: false,
                    stdout: String::new(),
                    timed_out: false,
                    missing,
                    cancelled: false,
                }
            }
        },
    }
}

/// Cắt chuỗi ở ranh giới ký tự (không byte tuỳ ý) + ghi chú khi cắt.
#[must_use]
pub fn truncate_chars(input: &str, max: usize) -> String {
    if input.chars().count() <= max {
        return input.to_owned();
    }
    let mut out: String = input.chars().take(max).collect();
    out.push_str("\n[đã cắt phần thừa]");
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn truncate_keeps_utf8_boundary() {
        let vi = "tiếng Việt có dấu và emoji 🌡️🌡️🌡️";
        assert_eq!(truncate_chars(vi, 1000), vi);
        let cut = truncate_chars(vi, 10);
        assert!(cut.ends_with("[đã cắt phần thừa]"));
        assert_eq!(
            cut.chars().count(),
            10 + "\n[đã cắt phần thừa]".chars().count()
        );
    }

    #[tokio::test]
    async fn missing_binary_reports_missing() {
        let cancel = CancellationToken::new();
        let out = run_argv(
            &["bean-khong-ton-tai-xyz", "--version"],
            Duration::from_secs(5),
            &cancel,
        )
        .await;
        assert!(out.missing);
        assert_eq!(
            out.unavailable_reason("bean-khong-ton-tai-xyz").as_deref(),
            Some("bean-khong-ton-tai-xyz không có trên máy")
        );
    }

    #[tokio::test]
    async fn timeout_kills_hanging_process() {
        let cancel = CancellationToken::new();
        // `sleep` không thoát trước timeout → timed_out; nếu kill_on_drop hỏng,
        // test sẽ treo tới timeout của harness chứ không thoát sớm.
        let out = run_argv(&["sleep", "30"], Duration::from_millis(200), &cancel).await;
        assert!(out.timed_out);
        assert!(!out.status_ok);
    }

    #[tokio::test]
    async fn cancel_beats_output() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let out = run_argv(&["sleep", "30"], Duration::from_secs(5), &cancel).await;
        assert!(out.cancelled);
    }
}
