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

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use axum::Json;
use axum::extract::connect_info::ConnectInfo;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use bean_security::{AuditLog, entry_now};
use bean_settings::{SecretSlotRegistry, SecretStore};
use bean_streamer::StreamerCtl;
use bean_types::config::SECRETS_FILE;
use secrecy::SecretString;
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
    let store = SecretStore::new(secrets_env_path(&state));
    let configured = store
        .snapshot()
        .ok()
        .is_some_and(|snap| snap.get(RTMP_ENV_KEY).is_some());
    Ok(Json(LiveRtmpSettingsResponse { configured }))
}

/// `PUT /api/live/rtmp-url` — write the RTMPS URL into the unified
/// `data.dir/secrets.env` store (atomic 0600 + fd-lock) and restart the relay.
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
        return Err(invalid_url_failure("RTMPS URL must not be empty"));
    }
    if url.chars().any(char::is_whitespace) {
        return Err(invalid_url_failure("RTMPS URL must not contain whitespace"));
    }
    if !(url.starts_with("rtmp://") || url.starts_with("rtmps://")) {
        return Err(invalid_url_failure(
            "RTMPS URL must start with `rtmp://` or `rtmps://`",
        ));
    }
    if url.chars().count() > RTMP_URL_MAX_CHARS {
        return Err(invalid_url_failure("RTMPS URL is too long"));
    }
    let audit = required_audit(&state)?;
    let store = SecretStore::new(secrets_env_path(&state));
    let replaced = store
        .snapshot()
        .ok()
        .is_some_and(|snap| snap.get(RTMP_ENV_KEY).is_some());
    let registry = SecretSlotRegistry::from_names(&[RTMP_ENV_KEY]);
    store
        .set(&registry, RTMP_ENV_KEY, SecretString::from(url.to_owned()))
        .map_err(|error| {
            tracing::warn!(error = %error, "failed to write RTMPS URL to secrets.env");
            ApiFailure::internal()
        })?;
    record_rtmp_audit(&audit, &user_id, replaced);
    let restarted = restart_relay(&state).await;
    Ok(Json(LiveRtmpUrlPutResponse {
        ok: true,
        restarted,
    }))
}

fn invalid_url_failure(message: &str) -> ApiFailure {
    ApiFailure::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid_url", message)
}

/// Unified secret store path (`data.dir/secrets.env`).
fn secrets_env_path(state: &WebState) -> PathBuf {
    state.config.data.dir.join(SECRETS_FILE)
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
    fn secret_store_roundtrip_for_rtmp_url() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SECRETS_FILE);
        let store = SecretStore::new(path);
        let registry = SecretSlotRegistry::from_names(&[RTMP_ENV_KEY]);
        store
            .set(
                &registry,
                RTMP_ENV_KEY,
                SecretString::from("rtmps://example.com/live/key".to_owned()),
            )
            .unwrap();
        let snap = store.snapshot().unwrap();
        assert!(snap.get(RTMP_ENV_KEY).is_some());
    }

    #[test]
    fn clamp_chars_respects_utf8_boundary() {
        assert_eq!(clamp_chars("xin chào", 20), "xin chào");
        assert_eq!(clamp_chars("tiếng việt có dấu", 6), "tiếng …");
        assert_eq!(clamp_chars("ab🎉cd", 3), "ab🎉…");
    }
}
