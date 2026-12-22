//! Types và constants dùng chung cho sandbox.

use std::path::PathBuf;

use bean_types::config::SandboxConfig;

/// Trần ký tự mỗi stream (stdout/stderr) trước khi ghép thành output tool.
pub(super) const MAX_STREAM_CHARS: usize = 10_000;

/// Biến môi trường cố định cho container **read-only** của M27 (`run_argv_readonly`).
///
/// Mục đích duy nhất: **đẩy mọi thứ runner thường ghi ra ngoài cây thư mục dự án** —
/// thư mục build của cargo, cache registry, cache bytecode của vitest, `.pytest_cache` —
/// vào `/tmp` của container (được `--rm` xoá ngay sau khi chạy). Nhờ vậy `cargo test` /
/// `vitest` / `pytest` build được và chạy được trong khi workspace mount `:ro`.
///
/// `HOME=/tmp` chặn nhiều runner ghi cache theo `$HOME`; `TMPDIR` phục vụ công cụ tạm
/// file tạm của Node/Python. `CARGO_NET_OFFLINE` **không** đặt ở đây: `cargo_test` mặc
/// định cần mạng (xem `docs/decisions.md` D17.2).
pub(super) const READONLY_ENV: &[(&str, &str)] = &[
    ("CARGO_TARGET_DIR", "/tmp/target"),
    ("CARGO_HOME", "/tmp/cargo"),
    ("HOME", "/tmp"),
    ("TMPDIR", "/tmp"),
    // vitest: cache theo project root mặc định (node_modules/.vite) — ép ra /tmp.
    ("XDG_CACHE_HOME", "/tmp/cache"),
    // pytest: tắt ghi `.pytest_cache` trong workdir (đọc-only ⇒ sẽ crash nếu còn bật).
    ("PYTHONDONTWRITEBYTECODE", "1"),
];

/// Kết quả một lệnh shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellOutcome {
    /// Exit code (`None` = tiến trình bị kill, không có code — ví dụ timeout).
    pub exit_code: Option<i32>,
    /// stdout (đã cắt ở ranh giới UTF-8).
    pub stdout: String,
    /// stderr (đã cắt ở ranh giới UTF-8).
    pub stderr: String,
}

/// Lỗi sandbox.
#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
    /// Vượt quá thời gian cho phép — container/tiến trình đã bị kill.
    #[error("lệnh vượt quá {0}s — đã bị kill")]
    Timeout(u64),
    /// Người dùng huỷ run khi lệnh đang chạy.
    #[error("lệnh bị huỷ bởi người dùng")]
    Cancelled,
    /// Không khởi động được lệnh (thiếu docker, sai image, I/O...).
    #[error("không chạy được lệnh: {0}")]
    Launch(String),
}

/// Cấu hình sandbox + workspace.
#[derive(Debug, Clone)]
pub(crate) struct SandboxInner {
    pub(super) cfg: SandboxConfig,
    pub(super) workspace: PathBuf,
}
