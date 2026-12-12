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
use bean_types::config::{LIVE_TAG, LiveConfig, STREAMER_TAG, StreamerConfig};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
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
///
/// Dùng chung cho tool agent (`streamer_status`/`streamer_control`) và REST
/// auto-start của `bean-web` (D33.9: `POST /api/streamer/offer` tự chạy
/// `streamerctl start` khi relay chưa nối được) — nhờ vậy bất biến "spawn argv
/// cố định, không shell" chỉ nằm ở một nơi duy nhất này.
#[derive(Debug, Clone)]
pub struct StreamerCtl {
    ctl: String,
    timeout: Duration,
}

impl StreamerCtl {
    pub fn from_config(config: &StreamerConfig) -> Self {
        Self {
            ctl: config.ctl.trim().to_string(),
            timeout: Duration::from_secs(config.timeout_seconds),
        }
    }

    /// Chạy `streamerctl <args…>`, trả `(stdout+stderr, lệnh có thoát thành công)`.
    ///
    /// Spawn trực tiếp bằng argv — **không** qua shell, không nội suy chuỗi. Hết
    /// timeout hoặc bị huỷ thì child bị kill (`kill_on_drop`): `systemctl` treo
    /// không được giữ slot của agent loop.
    pub async fn run_with_status(
        &self,
        args: &[&str],
        cancel: &CancellationToken,
    ) -> Result<(String, bool), ToolError> {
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
                    Ok((text, out.status.success()))
                }
                Err(error) => Err(ToolError::Io(format!(
                    "không chạy được streamerctl ({}): {error} — kiểm [streamer].ctl trong \
                     bean.toml và exec bit của script",
                    self.ctl
                ))),
            },
        }
    }

    /// Chạy `streamerctl <args…>` và trả stdout+stderr thô. Exit code được nhúng
    /// vào text (dòng `[streamerctl thoát với mã …]`) — tool agent chỉ hiển thị
    /// báo cáo nên không cần tách; caller cần phân biệt thành công hãy dùng
    /// [`Self::run_with_status`].
    async fn run(&self, args: &[&str], cancel: &CancellationToken) -> Result<String, ToolError> {
        self.run_with_status(args, cancel)
            .await
            .map(|(text, _ok)| text)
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

/// Tham số của `live_status` — rỗng (chỉ đọc trạng thái).
#[derive(Debug, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct LiveStatusParams;

/// Hành động của `live_control`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum LiveAction {
    /// Dừng livestream đang chạy.
    Stop,
}

/// Tham số của `live_control`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LiveControlParams {
    /// Hành động: `stop`.
    pub action: LiveAction,
}

/// Phân thân HTTP gọi API của bean-streamer (host:port từ `[live].http`).
#[derive(Debug, Clone)]
struct LiveCtl {
    client: reqwest::Client,
    base_url: String,
}

impl LiveCtl {
    fn from_config(config: &LiveConfig) -> Result<Self, ToolError> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(config.offer_timeout_seconds))
            .build()
            .map_err(|e| ToolError::Io(format!("không tạo được reqwest client cho live: {e}")))?;
        Ok(Self {
            client,
            base_url: format!("http://{}", config.http.trim()),
        })
    }

    async fn get_status(&self) -> Result<String, ToolError> {
        let resp: LiveStatusResponse = self
            .client
            .get(format!("{}/api/live/status", self.base_url))
            .send()
            .await
            .map_err(|e| ToolError::Io(format!("không liên kết được bean-streamer: {e}")))?
            .json()
            .await
            .map_err(|e| ToolError::Io(format!("không đọc được phản hồi status: {e}")))?;
        Ok(serde_json::to_string(&resp).unwrap_or_default())
    }

    async fn post_control(&self, action: &str) -> Result<LiveControlResponse, ToolError> {
        let resp = self
            .client
            .post(format!("{}/api/live/control", self.base_url))
            .json(&serde_json::json!({ "action": action }))
            .send()
            .await
            .map_err(|e| ToolError::Io(format!("không liên kết được bean-streamer: {e}")))?;
        let status = resp.status();
        let body: LiveControlResponse = resp
            .json()
            .await
            .map_err(|e| ToolError::Io(format!("không đọc được phản hồi control: {e}")))?;
        if !status.is_success() {
            return Err(ToolError::Io(format!(
                "bean-streamer trả {status}: {}",
                body.message
            )));
        }
        Ok(body)
    }
}

/// Phản hồi HTTP `/api/live/status` của bean-streamer.
#[derive(Debug, Deserialize, Serialize)]
struct LiveStatusResponse {
    state: String,
    last_error: Option<String>,
    rtmp_configured: bool,
}

/// Phản hồi HTTP `/api/live/control` của bean-streamer.
#[derive(Debug, Deserialize, Serialize)]
struct LiveControlResponse {
    ok: bool,
    message: String,
}

/// Dựng tool `live_status` (Safe — chỉ đọc trạng thái livestream).
pub fn live_status(config: &LiveConfig) -> Result<Arc<dyn Tool>, ToolError> {
    let ctl = LiveCtl::from_config(config)?;
    Ok(Arc::new(
        TypedTool::new(
            "live_status",
            bean_types::Risk::Safe,
            move |_ctx: &ToolCtx, _p: LiveStatusParams| {
                let ctl = ctl.clone();
                async move { ctl.get_status().await }
            },
        )
        .description(
            "Xem trạng thái livestream hiện tại (idle / streaming / error), lỗi cuối và xem RTMPS đã cấu hình chưa. Chỉ đọc.",
        )
        .untrusted()
        .requires_tags([LIVE_TAG]),
    ))
}

/// Dựng tool `live_control` (Dangerous — dừng livestream; start cần SDP offer qua UI).
pub fn live_control(config: &LiveConfig) -> Result<Arc<dyn Tool>, ToolError> {
    let ctl = LiveCtl::from_config(config)?;
    Ok(Arc::new(
        TypedTool::new(
            "live_control",
            bean_types::Risk::Dangerous,
            move |_ctx: &ToolCtx, p: LiveControlParams| {
                let ctl = ctl.clone();
                async move {
                    match p.action {
                        LiveAction::Stop => {
                            let resp = ctl.post_control("stop").await?;
                            if resp.ok {
                                Ok(resp.message)
                            } else {
                                Err(ToolError::Io(format!(
                                    "bean-streamer báo lỗi: {}",
                                    resp.message
                                )))
                            }
                        }
                    }
                }
            },
        )
        .description(
            "Dừng livestream đang chạy (ngắt WebRTC peer và kill ffmpeg). Start livestream bắt buộc qua UI /live (trình duyệt gửi SDP offer). Mỗi lần gọi đều phải người dùng xác nhận — không có 'cho phép trong phiên'.",
        )
        .untrusted()
        .requires_tags([LIVE_TAG]),
    ))
}
