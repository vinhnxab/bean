//! Proxy signaling cho Bean Streamer livestream ingest (M36): trình duyệt gửi SDP
//! offer (webcam/màn hình sendonly) qua Bean, bean-streamer trả answer để client
//! đặt làm remote description. Cookie phiên của Bean là hàng rào duy nhất; guard
//! Origin/CSRF tầng `/api` áp sẵn.
//!
//! # Ranh giới
//!
//! * Chỉ **signaling** đi qua đây; media WebRTC/P2P và ffmpeg push RTMPS diễn ra
//!   trực tiếp giữa trình duyệt và bean-streamer.
//! * Lỗi bean-streamer được map giữ nguyên mã HTTP (400/501) kèm JSON `{code,message}`
//!   chuẩn của Bean.
//! * **M36.1 — nhập URL RTMPS trên UI** (`GET /api/live/settings`, `PUT
//!   /api/live/rtmp-url`): ghi `BEAN_LIVE_TIKTOK_RTMP_URL` vào env của
//!   bean-streamer (D34.8) rồi `streamerctl restart`. Admin + step-up mật khẩu
//!   (đối xứng PUT /api/secrets), ghi atomic 0600, giá trị URL (chứa stream key)
//!   không bao giờ log/audit/trả lại.

use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::Json;
use axum::extract::connect_info::ConnectInfo;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use bean_security::{AuditLog, entry_now};
use bean_streamer::StreamerCtl;
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use crate::api_types::{
    LiveAnswerResponse, LiveOfferRequest, LiveRtmpSettingsResponse, LiveRtmpUrlPutRequest,
    LiveRtmpUrlPutResponse,
};

use super::rest_settings::{peer_ip, require_admin, required_audit, step_up};
use super::{ApiFailure, ApiResult, WebState, require_user};

/// Tên biến env của bean-streamer chứa URL RTMPS đích (kèm stream key, D34.8).
const RTMP_ENV_KEY: &str = "BEAN_LIVE_TIKTOK_RTMP_URL";

/// Trần ký tự URL RTMPS — URL thật ngắn hơn hẳn; trần này chỉ chặn rác.
const RTMP_URL_MAX_CHARS: usize = 2048;

/// Trần ký tự output `streamerctl restart` đưa vào log — cùng lý do với
/// `AUTO_START_DETAIL_CHARS` của rest_streamer.
const RESTART_DETAIL_CHARS: usize = 400;

/// Trần chờ bean-streamer trả answer. WebRTC gather ICE vài giây; 30s đủ dư.
const LIVE_TIMEOUT_SECONDS: u64 = 30;

/// Lỗi JSON của bean-streamer: `{"error": "...", "detail": "..."}` (mã 400/501).
#[derive(Deserialize)]
struct RelayError {
    error: String,
    #[serde(default)]
    detail: String,
}

/// `POST /api/live/offer` — forward SDP offer tới bean-streamer, trả answer.
///
/// Không gate theo `[live].enabled`: cờ đó chỉ chặn nhóm tool của agent, còn trang
/// `/live` là bề mặt người dùng — bean-streamer không chạy thì nhận 502 rõ ràng.
pub(super) async fn live_offer(
    State(state): State<WebState>,
    jar: CookieJar,
    Json(request): Json<LiveOfferRequest>,
) -> ApiResult<Json<LiveAnswerResponse>> {
    require_user(&state, &jar).await?;
    if request.kind != "offer" || request.sdp.trim().is_empty() {
        return Err(ApiFailure::new(
            StatusCode::BAD_REQUEST,
            "invalid_offer",
            "cần SDP offer không rỗng (type = \"offer\")",
        ));
    }
    let answer = forward_offer(&state, &request).await?;
    Ok(Json(answer))
}

/// Gửi offer tới bean-streamer và diễn giải đáp trả thành answer hoặc lỗi có mã ổn định.
async fn forward_offer(
    state: &WebState,
    request: &LiveOfferRequest,
) -> Result<LiveAnswerResponse, ApiFailure> {
    let base = format!(
        "http://{}/api/live/offer",
        state.config.live.http.trim().trim_end_matches('/')
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(LIVE_TIMEOUT_SECONDS))
        .build()
        .map_err(|_| ApiFailure::internal())?;
    let response = client
        .post(&base)
        .json(request)
        .send()
        .await
        .map_err(|error| {
            tracing::warn!(%error, relay = %base, "bean-streamer không phản hồi");
            ApiFailure::new(
                StatusCode::BAD_GATEWAY,
                "live_unreachable",
                "dịch vụ livestream không phản hồi — khởi động bean-streamer trước",
            )
        })?;
    let status = response.status();
    let payload: serde_json::Value = response.json().await.map_err(|error| {
        tracing::warn!(%error, relay = %base, "bean-streamer trả body không phải JSON");
        ApiFailure::new(
            StatusCode::BAD_GATEWAY,
            "live_invalid_response",
            "bean-streamer trả đáp án không đọc được",
        )
    })?;
    if status.is_success() {
        let answer: LiveAnswerResponse = serde_json::from_value(payload).map_err(|error| {
            tracing::warn!(%error, relay = %base, "answer bean-streamer thiếu trường type/sdp");
            ApiFailure::new(
                StatusCode::BAD_GATEWAY,
                "live_invalid_response",
                "bean-streamer trả answer thiếu trường type/sdp",
            )
        })?;
        return Ok(answer);
    }
    // Lỗi nghiệp vụ của bean-streamer (400/501): giữ nguyên mã HTTP, gói JSON lỗi
    // chuẩn của Bean.
    let relay: RelayError = serde_json::from_value(payload).unwrap_or(RelayError {
        error: "live_error".to_string(),
        detail: String::new(),
    });
    let message = if relay.detail.is_empty() {
        format!("bean-streamer từ chối: {}", relay.error)
    } else {
        format!("bean-streamer từ chối: {}", relay.detail)
    };
    Err(ApiFailure::new(status, "live_rejected", message))
}

// ────────── M36.1: GET /api/live/settings + PUT /api/live/rtmp-url ──────────

/// `GET /api/live/settings` — cờ cấu hình RTMPS cho UI trang Livestream.
///
/// Đọc env file của relay thay vì hỏi relay: hoạt động cả khi bean-streamer
/// chưa chạy (đúng lúc người dùng cần dán URL đầu tiên). Chỉ trả cờ, không giá trị.
pub(super) async fn live_rtmp_settings(
    State(state): State<WebState>,
    jar: CookieJar,
) -> ApiResult<Json<LiveRtmpSettingsResponse>> {
    require_user(&state, &jar).await?;
    Ok(Json(LiveRtmpSettingsResponse {
        configured: env_has_value(&streamer_env_path(), RTMP_ENV_KEY),
    }))
}

/// `PUT /api/live/rtmp-url` — dán URL RTMPS vào env của bean-streamer rồi khởi
/// động lại dịch vụ. Chuỗi bước khớp `PUT /api/secrets/{name}`: require_user →
/// admin → step-up → ghi → audit → trả trạng thái; khác ở bước restart relay
/// (lỗi restart không hủy kết quả đã lưu — URL bền trên đĩa).
pub(super) async fn live_rtmp_url_put(
    State(state): State<WebState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    jar: CookieJar,
    Json(request): Json<LiveRtmpUrlPutRequest>,
) -> ApiResult<Json<LiveRtmpUrlPutResponse>> {
    let user_id = require_user(&state, &jar).await?;
    require_admin(&state, &user_id)?;
    step_up(&state, &request.password, peer_ip(&peer))?;
    let url = request.url.trim();
    if url.is_empty() {
        return Err(invalid_url_failure("URL RTMPS không được để trống"));
    }
    // URL hợp lệ không có whitespace; chặn cả newline nội tại — nếu lọt qua sẽ đẻ
    // dòng env giả mạo trong file systemd đọc mỗi dòng là một biến.
    if url.chars().any(char::is_whitespace) {
        return Err(invalid_url_failure("URL không được chứa khoảng trắng"));
    }
    if !(url.starts_with("rtmp://") || url.starts_with("rtmps://")) {
        return Err(invalid_url_failure(
            "URL phải bắt đầu bằng `rtmp://` hoặc `rtmps://`",
        ));
    }
    if url.chars().count() > RTMP_URL_MAX_CHARS {
        return Err(invalid_url_failure("URL quá dài"));
    }
    let audit = required_audit(&state)?;
    let replaced =
        update_streamer_env(&streamer_env_path(), RTMP_ENV_KEY, url).map_err(|error| {
            tracing::warn!(error = %error, "ghi env bean-streamer thất bại");
            ApiFailure::internal()
        })?;
    // Audit chỉ tên hành động + biến env — KHÔNG giá trị URL (chứa stream key).
    record_rtmp_audit(&audit, &user_id, replaced);
    let restarted = restart_relay(&state).await;
    Ok(Json(LiveRtmpUrlPutResponse {
        ok: true,
        restarted,
    }))
}

/// Lỗi 422 cho URL không hợp lệ — thông điệp đủ rõ để UI hiển thị thẳng.
fn invalid_url_failure(message: &str) -> ApiFailure {
    ApiFailure::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid_url", message)
}

/// Đường dẫn env của bean-streamer — khớp hardcode của `scripts/streamerctl`
/// (`$HOME/.config/bean-streamer/env`). Không có `$HOME` thì trả đường tương đối
/// để lỗi ghi vẫn rõ ràng thay vì panic.
fn streamer_env_path() -> PathBuf {
    std::env::var("HOME").map_or_else(
        |_| PathBuf::from(".config/bean-streamer/env"),
        |home| PathBuf::from(home).join(".config/bean-streamer/env"),
    )
}

/// `true` khi env file có dòng `KEY=value` với value khác rỗng — dòng comment
/// (`# KEY=…`) hoặc value trống không tính.
fn env_has_value(env_path: &Path, key: &str) -> bool {
    let Ok(content) = std::fs::read_to_string(env_path) else {
        return false;
    };
    content.lines().any(|line| {
        line.strip_prefix(key)
            .and_then(|rest| rest.strip_prefix('='))
            .is_some_and(|value| !value.trim().is_empty())
    })
}

/// Ghi `KEY=value` vào env file của bean-streamer: thay đúng dòng có sẵn (dù value
/// cũ trống), chưa có thì nối cuối; mọi dòng khác giữ nguyên. Ghi atomic (file tạm
/// cùng thư mục rồi rename) với quyền 0600, thư mục 0700 — cùng chuẩn secret của
/// Bean (mục 15.6) và an toàn khi relay đang đọc file. Trả `true` khi dòng cũ đã
/// tồn tại (ghi đè), `false` khi nối mới.
fn update_streamer_env(env_path: &Path, key: &str, value: &str) -> std::io::Result<bool> {
    // Phòng thủ tại nguồn: CR/LF trong value sẽ đẻ dòng env giả mạo. Handler đã
    // trim + từ chối whitespace, nhưng hàm thuần tự vệ độc lập với caller.
    let value: String = value
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let existing = std::fs::read_to_string(env_path).unwrap_or_default();
    let new_line = format!("{key}={value}");
    let mut replaced = false;
    let mut lines: Vec<String> = existing
        .lines()
        .map(|line| {
            if line.starts_with(key) && line[key.len()..].starts_with('=') {
                replaced = true;
                new_line.clone()
            } else {
                line.to_owned()
            }
        })
        .collect();
    if !replaced {
        lines.push(new_line);
    }
    // Kết thúc bằng newline để lần nối sau không dính dòng cũ.
    let mut content = lines.join("\n");
    content.push('\n');

    if let Some(parent) = env_path.parent() {
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }
    // File tạm mở sẵn mode 0600 — không có khoảng cửa sổ quyền lỏng giữa create
    // và chmod. Rename cùng filesystem là nguyên tử.
    let tmp_path = env_path.with_extension("tmp");
    {
        #[cfg(unix)]
        let mut tmp = {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&tmp_path)?
        };
        #[cfg(not(unix))]
        let mut tmp = std::fs::File::create(&tmp_path)?;
        tmp.write_all(content.as_bytes())?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp_path, env_path)?;
    Ok(replaced)
}

/// Khởi động lại bean-streamer để URL mới có hiệu lực (`streamerctl restart` —
/// idempotent, cùng argv cố định không shell với tool streamer). Lỗi (không có
/// systemd ở instabox…) chỉ hạ cờ `restarted` — URL đã lưu bền trên đĩa.
async fn restart_relay(state: &WebState) -> bool {
    let ctl = StreamerCtl::from_config(&state.config.streamer);
    let cancel = CancellationToken::new();
    match ctl.run_with_status(&["restart"], &cancel).await {
        Ok((_, true)) => {
            tracing::info!("streamerctl restart xong sau khi lưu RTMPS");
            true
        }
        Ok((output, false)) => {
            tracing::warn!(
                detail = %clamp_chars(&output, RESTART_DETAIL_CHARS),
                "streamerctl restart thoát với lỗi sau khi lưu RTMPS"
            );
            false
        }
        Err(error) => {
            tracing::warn!(error = %error, "không chạy được streamerctl restart sau khi lưu RTMPS");
            false
        }
    }
}

/// Audit mutation RTMPS: chỉ sự kiện + tên biến env, không bao giờ giá trị URL
/// (chứa stream key — D34.8, mục 15.8).
fn record_rtmp_audit(audit: &AuditLog, user_id: &str, replaced: bool) {
    let mut entry = entry_now(
        0,
        "web",
        "live.rtmp_url",
        &serde_json::json!({ "env": RTMP_ENV_KEY, "replaced": replaced }),
    );
    entry.ok = Some(true);
    entry.decision = "allow";
    entry.decided_by = user_id.to_string();
    if let Err(error) = audit.record(&entry) {
        tracing::warn!(error = %error, "không ghi được audit live.rtmp_url");
    }
}

/// Cắt chuỗi ở ranh giới ký tự UTF-8 — cắt theo byte tuỳ ý sẽ panic (mục 22.9).
fn clamp_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let cut: String = text.chars().take(max_chars).collect();
    format!("{cut}…")
}

#[cfg(test)]
mod tests {
    // Test module: unwrap/expect/panic được phép — cùng quy ước với tests/.
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    #[test]
    fn update_env_appends_when_file_missing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("env");
        let replaced = update_streamer_env(&path, "KEY", "value").unwrap();
        assert!(!replaced, "file chưa tồn tại ⇒ nối mới");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "KEY=value\n");
    }

    #[test]
    fn update_env_replaces_existing_and_keeps_other_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("env");
        std::fs::write(
            &path,
            "BEAN_STREAMER_RTSP_URL=rtsp://cam\nKEY=old\nOTHER=1\n",
        )
        .unwrap();
        let replaced = update_streamer_env(&path, "KEY", "new").unwrap();
        assert!(replaced);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "BEAN_STREAMER_RTSP_URL=rtsp://cam\nKEY=new\nOTHER=1\n"
        );
    }

    #[test]
    fn update_env_replaces_line_with_empty_value() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("env");
        std::fs::write(&path, "KEY=\n").unwrap();
        assert!(update_streamer_env(&path, "KEY", "rtmps://x").unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "KEY=rtmps://x\n");
    }

    #[test]
    fn update_env_strips_newlines_from_value() {
        // Phòng thủ tại nguồn: newline trong value bị thay bằng space thay vì đẻ
        // dòng env giả mạo (systemd đọc mỗi dòng là một biến).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("env");
        update_streamer_env(&path, "KEY", "a\nEVIL=1\r\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "KEY=a EVIL=1  \n");
        assert!(env_has_value(&path, "KEY"));
    }

    #[cfg(unix)]
    #[test]
    fn update_env_sets_permissions_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("subdir").join("env");
        update_streamer_env(&path, "KEY", "v").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "env file phải là 0600");
    }

    #[test]
    fn env_has_value_ignores_comments_and_empty_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("env");
        std::fs::write(&path, "# KEY=commented\nKEY=\nOTHER=1\n").unwrap();
        assert!(
            !env_has_value(&path, "KEY"),
            "comment và value rỗng không tính"
        );
        std::fs::write(&path, "# KEY=commented\nKEY=rtmps://x\n").unwrap();
        assert!(env_has_value(&path, "KEY"));
    }

    #[test]
    fn env_has_value_missing_file_is_false() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!env_has_value(&dir.path().join("khong-ton-tai"), "KEY"));
    }

    #[test]
    fn clamp_chars_respects_utf8_boundary() {
        assert_eq!(clamp_chars("xin chào", 20), "xin chào");
        assert_eq!(clamp_chars("tiếng việt có dấu", 6), "tiếng …");
        assert_eq!(clamp_chars("ab🎉cd", 3), "ab🎉…");
    }
}
