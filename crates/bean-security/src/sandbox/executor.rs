//! Executor logic — chạy lệnh trong Docker hoặc Host mode.

use std::path::PathBuf;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::helpers::{
    KillContainerGuard, cap_stream, host_shell_args, kill_container, spawn_with_busy_retry,
};
use super::types::{SandboxError, ShellOutcome};

/// Chạy `docker run ...` (argv đầy đủ đã dựng ở `Sandbox::docker_run_args`),
/// đua với timeout + cancel. Timeout/cancel ⇒ `docker kill <tên>` rồi trả lỗi.
pub(super) async fn run_docker(
    args: Vec<String>,
    name: String,
    timeout_secs: u64,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<ShellOutcome, SandboxError> {
    let child = tokio::process::Command::new("docker")
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        // Huỷ future (timeout/cancel) → kill luôn tiến trình docker client.
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| SandboxError::Launch(format!("không khởi động được docker: {e}")))?;

    let mut guard = KillContainerGuard {
        name: name.clone(),
        armed: true,
    };

    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(SandboxError::Cancelled),
        _ = tokio::time::sleep(timeout) => Err(SandboxError::Timeout(timeout_secs)),
        res = child.wait_with_output() => {
            let output =
                res.map_err(|e| SandboxError::Launch(format!("docker run lỗi: {e}")))?;
            if !output.status.success() && output.stderr.is_empty() && output.stdout.is_empty() {
                // docker không chạy được (thiếu image/daemon...) — báo rõ cho model.
                Err(SandboxError::Launch(format!(
                    "docker exit {}: không có output — kiểm tra image sandbox đã tồn tại chưa \
                     (`docker pull <image>`)",
                    output.status.code().unwrap_or(-1),
                )))
            } else {
                Ok(ShellOutcome {
                    exit_code: output.status.code(),
                    stdout: cap_stream(String::from_utf8_lossy(&output.stdout).into_owned()),
                    stderr: cap_stream(String::from_utf8_lossy(&output.stderr).into_owned()),
                })
            }
        }
    };

    match &result {
        // Lệnh đã kết thúc (kể cả lỗi launch): container đã dừng — không cần kill.
        Ok(_) | Err(SandboxError::Launch(_)) => guard.armed = false,
        // Timeout/Cancelled: kill_container đã chạy trong branch? Không — chạy đây cho
        // cả hai nhánh (bao gồm drop-khi-outer-timeout qua guard).
        Err(SandboxError::Timeout(_)) | Err(SandboxError::Cancelled) => {
            kill_container(&name).await;
            guard.armed = false; // kill_container đã lo, tránh kill lần hai ở Drop
        }
    }
    result
}

/// Chế độ host: chạy `<shell> -c <command>` (`sh` trên Unix, `cmd /C` trên Windows)
/// với cwd = workspace. Timeout/cancel ⇒ kill tiến trình.
pub(super) async fn run_host(
    command: &str,
    workspace: PathBuf,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<ShellOutcome, SandboxError> {
    let (program, args) = host_shell_args(command);
    let child = tokio::process::Command::new(program)
        .args(&args)
        .current_dir(&workspace)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| SandboxError::Launch(format!("không khởi động được {program}: {e}")))?;

    tokio::select! {
        biased;
        // Huỷ future (cancel/timeout) → kill_on_drop tự kill tiến trình shell.
        _ = cancel.cancelled() => Err(SandboxError::Cancelled),
        _ = tokio::time::sleep(timeout) => Err(SandboxError::Timeout(timeout.as_secs())),
        res = child.wait_with_output() => {
            let output =
                res.map_err(|e| SandboxError::Launch(format!("{program} lỗi: {e}")))?;
            Ok(ShellOutcome {
                exit_code: output.status.code(),
                stdout: cap_stream(String::from_utf8_lossy(&output.stdout).into_owned()),
                stderr: cap_stream(String::from_utf8_lossy(&output.stderr).into_owned()),
            })
        }
    }
}

/// Chế độ host, **exec trực tiếp** argv (không qua `sh -c`) — dùng cho scanner (M23, D14.5).
///
/// `command` đã được dựng sẵn ở `Sandbox::run_argv`, nên không có tầng shell nào diễn giải
/// ký tự trong tham số.
pub(super) async fn run_host_argv(
    command: tokio::process::Command,
    timeout: Duration,
    cancel: &CancellationToken,
) -> Result<ShellOutcome, SandboxError> {
    let child = spawn_with_busy_retry(command, cancel).await?;

    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(SandboxError::Cancelled),
        _ = tokio::time::sleep(timeout) => Err(SandboxError::Timeout(timeout.as_secs())),
        res = child.wait_with_output() => {
            let output =
                res.map_err(|e| SandboxError::Launch(format!("scanner lỗi: {e}")))?;
            Ok(ShellOutcome {
                exit_code: output.status.code(),
                stdout: cap_stream(String::from_utf8_lossy(&output.stdout).into_owned()),
                stderr: cap_stream(String::from_utf8_lossy(&output.stderr).into_owned()),
            })
        }
    }
}
