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

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;

use crate::api_types::{LiveAnswerResponse, LiveOfferRequest};

use super::{ApiFailure, ApiResult, WebState, require_user};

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
