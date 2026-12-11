//! Tool `streamer_status` / `streamer_control` — điều khiển dịch vụ relay RTSP→WebRTC
//! cho camera (M35).
//!
//! Ranh giới thiết kế (bám theo pattern `qa_test` M27 và `security_scan` M23):
//!
//! * Relay chạy **tách tiến trình** (`bean-streamer` dưới systemd --user); bean không
//!   nhúng server media vào tiến trình chính. Tool chỉ gọi `streamerctl` — argv cố
//!   định, **không** có tham số `command`/`argv` tự do (D14.5): model chỉ chọn action
//!   trong enum, mọi argv thật sự do code dựng.
//! * `streamer_status` là `Safe` (chỉ đọc); `streamer_control` là `Confirm` —
//!   start/stop/restart dịch vụ là hành động có tác dụng thật, luôn hỏi lại.
//! * Cả hai gắn tag RBAC [`STREAMER_TAG`]: chỉ role được cấp (mặc định `it-security`,
//!   `security-scan`, `admin`) mới thấy.
//! * Output của `streamerctl` (status, log journald) là nội dung ngoài lõi ⇒
//!   `.untrusted()` bọc `<untrusted_content>` và bật cờ cho lượt (mục 15.4).

use std::sync::Arc;
use std::time::Duration;

use bean_tools::{Tool, ToolCtx, ToolError, TypedTool};
use bean_types::config::STREAMER_TAG;
use bean_types::config::StreamerConfig;
use schemars::JsonSchema;
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

/// Trần cho số dòng log journald một lần lấy — khớp `validate()` của `[streamer]`.
const MAX_LOG_TAIL_LINES: u32 = 500;

/// Tham số của `streamer_status`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StreamerStatusParams {
    /// Kèm N dòng log journald gần nhất (0..=500). Bỏ trống ⇒ chỉ trả status tóm tắt.
    #[serde(default)]
    pub logs: Option<u32>,
}

/// Hành động của `streamer_control`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum StreamerAction {
    /// Khởi động dịch vụ bean-streamer.
    Start,
    /// Dừng dịch vụ.
    Stop,
    /// Restart — dùng sau khi cài bản binary mới hoặc sửa env.
    Restart,
}

/// Tham số của `streamer_control`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StreamerControlParams {
    /// Hành động: `start` | `stop` | `restart`.
    pub action: StreamerAction,
}

/// Bộ điều khiển chung: đường dẫn `streamerctl` + timeout từ `[streamer]`.
#[derive(Debug, Clone)]
struct StreamerCtl {
    ctl: String,
    timeout: Duration,
}

impl StreamerCtl {
    fn from_config(config: &StreamerConfig) -> Self {
        Self {
            ctl: config.ctl.trim().to_string(),
            timeout: Duration::from_secs(config.timeout_seconds),
        }
    }

    /// Chạy `streamerctl <args…>` và trả stdout+stderr thô.
    ///
    /// Spawn trực tiếp bằng argv — **không** qua shell, không nội suy chuỗi. Hết
    /// timeout hoặc bị huỷ thì child bị kill (`kill_on_drop`): `systemctl` treo
    /// không được giữ slot của agent loop.
    async fn run(&self, args: &[&str], cancel: &CancellationToken) -> Result<String, ToolError> {
        let mut cmd = tokio::process::Command::new(&self.ctl);
        cmd.args(args)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true);
        let fut = cmd.output();
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(ToolError::Io(
                "bạn đã huỷ lệnh streamerctl".to_owned(),
            )),
            _ = tokio::time::sleep(self.timeout) => Err(ToolError::Io(format!(
                "streamerctl hết thời gian chờ ({:?}) — tiến trình đã bị kill",
                self.timeout
            ))),
            outcome = fut => match outcome {
                Ok(out) => {
                    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
                    if !out.stderr.is_empty() {
                        text.push_str("\n--- stderr ---\n");
                        text.push_str(&String::from_utf8_lossy(&out.stderr));
                    }
                    if !out.status.success() {
                        text.push_str(&format!(
                            "\n[streamerctl thoát với mã {:?}]",
                            out.status.code()
                        ));
                    }
                    Ok(text)
                }
                Err(error) => Err(ToolError::Io(format!(
                    "không chạy được streamerctl ({}): {error} — kiểm [streamer].ctl trong \
                     bean.toml và exec bit của script",
                    self.ctl
                ))),
            },
        }
    }
}

/// Dựng tool `streamer_status` (Safe — chỉ đọc) từ `[streamer]`.
#[must_use]
pub fn streamer_status(config: &StreamerConfig) -> Arc<dyn Tool> {
    let ctl = StreamerCtl::from_config(config);
    let default_tail = config.logs_tail_lines;
    Arc::new(
        TypedTool::new(
            "streamer_status",
            bean_types::Risk::Safe,
            move |ctx: &ToolCtx, p: StreamerStatusParams| {
                let ctl = ctl.clone();
                // `async move` không được mượn `ctx` (xem docs `typed.rs`): lấy trước
                // những gì handler cần rồi mới vào block.
                let cancel = ctx.cancel.clone();
                async move {
                    let tail = match p.logs {
                        None => (default_tail > 0).then_some(default_tail.min(MAX_LOG_TAIL_LINES)),
                        Some(n) => Some(n.min(MAX_LOG_TAIL_LINES)),
                    };
                    let mut report = ctl.run(&["status"], &cancel).await?;
                    if let Some(n) = tail
                        && n > 0
                    {
                        report.push_str("\n\n--- log journald (cuối ");
                        report.push_str(&n.to_string());
                        report.push_str(" dòng) ---\n");
                        report.push_str(&ctl.run(&["logs", "-n", &n.to_string()], &cancel).await?);
                    }
                    Ok(report)
                }
            },
        )
        .description(
            "Xem trạng thái dịch vụ Bean Streamer (relay RTSP→WebRTC cho camera): unit \
             systemd đang chạy hay không, tiến trình, port 8765, và (tuỳ chọn) log journald \
             gần nhất. Chỉ đọc — muốn start/stop/restart hãy dùng streamer_control.",
        )
        .untrusted()
        .requires_tags([STREAMER_TAG]),
    )
}

/// Dựng tool `streamer_control` (Confirm — start/stop/restart dịch vụ).
#[must_use]
pub fn streamer_control(config: &StreamerConfig) -> Arc<dyn Tool> {
    let ctl = StreamerCtl::from_config(config);
    Arc::new(
        TypedTool::new(
            "streamer_control",
            bean_types::Risk::Confirm,
            move |ctx: &ToolCtx, p: StreamerControlParams| {
                let ctl = ctl.clone();
                let cancel = ctx.cancel.clone();
                async move {
                    let action = match p.action {
                        StreamerAction::Start => "start",
                        StreamerAction::Stop => "stop",
                        StreamerAction::Restart => "restart",
                    };
                    let output = ctl.run(&[action], &cancel).await?;
                    Ok(format!("streamerctl {action} đã chạy.\n\n{output}"))
                }
            },
        )
        .description(
            "Điều khiển dịch vụ Bean Streamer (relay RTSP→WebRTC cho camera): start, stop \
             hoặc restart qua systemd --user. Mỗi lần gọi đều phải người dùng xác nhận. \
             Trạng thái hiện tại xem bằng streamer_status.",
        )
        .untrusted()
        .requires_tags([STREAMER_TAG]),
    )
}
