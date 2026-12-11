//! Proxy signaling cho Bean Streamer (D33.8): trình duyệt không nói chuyện trực
//! tiếp với relay `127.0.0.1:8765` — cổng đó không có xác thực, và từ điện thoại
//! `127.0.0.1` còn trỏ sai máy. Mọi SDP offer đi qua Bean: cookie phiên của Bean
//! là hàng rào duy nhất cần vượt, guard Origin/CSRF tầng `/api` áp sẵn.
//!
//! # Ranh giới
//!
//! * Chỉ **signaling** đi qua đây; media WebRTC vẫn nối P2P qua LAN (answer mang
//!   candidate `192.168.x` của relay). Từ bên ngoài LAN (instabox…) signaling
//!   thành công nhưng video không chạy — UI báo lỗi kết nối, đúng hành vi.
//! * SDP là dữ liệu từ trình duyệt: chỉ nhận `type = "offer"` + `sdp` không rỗng
//!   (cùng điều kiện relay kiểm), lỗi trả 400 ngay tại Bean.
//! * Lỗi relay được map giữ nguyên mã HTTP (400/409/501) kèm JSON `{code,message}`
//!   chuẩn của Bean — UI map theo status để hiện thông điệp tiếng Việt.

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;

use crate::api_types::{StreamerAnswerResponse, StreamerOfferRequest};

use super::{ApiFailure, ApiResult, WebState, require_user};

/// Trần chờ relay trả answer. Relay tự làm RTSP setup + chuẩn bị ICE trong lúc
/// xử lý offer — vài giây trên camera thật; 30s đủ dư mà không giữ slot request
/// vô hạn khi relay treo nửa chừng.
const RELAY_TIMEOUT_SECONDS: u64 = 30;

/// Lỗi JSON của relay: `{"error": "...", "detail": "..."}` (mã 400/409/501).
#[derive(Deserialize)]
struct RelayError {
    error: String,
    #[serde(default)]
    detail: String,
}

/// `POST /api/streamer/offer` — forward SDP offer tới relay, trả answer.
///
/// Không gate theo `[streamer].enabled`: cờ đó chỉ chặn nhóm tool của agent, còn
/// trang Camera là bề mặt người dùng — relay không chạy thì nhận 502 rõ ràng.
pub(super) async fn streamer_offer(
    State(state): State<WebState>,
    jar: CookieJar,
    Json(request): Json<StreamerOfferRequest>,
) -> ApiResult<Json<StreamerAnswerResponse>> {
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

/// Gửi offer tới relay và diễn giải đáp trả thành answer hoặc lỗi có mã ổn định.
async fn forward_offer(
    state: &WebState,
    request: &StreamerOfferRequest,
) -> Result<StreamerAnswerResponse, ApiFailure> {
    let base = format!(
        "http://{}/api/offer",
        state.config.streamer.http.trim().trim_end_matches('/')
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(RELAY_TIMEOUT_SECONDS))
        .build()
        .map_err(|_| ApiFailure::internal())?;
    let response = client
        .post(&base)
        .json(request)
        .send()
        .await
        .map_err(|error| {
            tracing::warn!(%error, relay = %base, "relay streamer không phản hồi");
            ApiFailure::new(
                StatusCode::BAD_GATEWAY,
                "relay_unreachable",
                "dịch vụ streamer không phản hồi — nhắn bean để khởi động (streamer_control start)",
            )
        })?;
    let status = response.status();
    let payload: serde_json::Value = response.json().await.map_err(|error| {
        tracing::warn!(%error, relay = %base, "relay streamer trả body không phải JSON");
        ApiFailure::new(
            StatusCode::BAD_GATEWAY,
            "relay_invalid_response",
            "relay trả đáp án không đọc được",
        )
    })?;
    if status.is_success() {
        let answer: StreamerAnswerResponse = serde_json::from_value(payload).map_err(|error| {
            tracing::warn!(%error, relay = %base, "answer relay thiếu trường type/sdp");
            ApiFailure::new(
                StatusCode::BAD_GATEWAY,
                "relay_invalid_response",
                "relay trả answer thiếu trường type/sdp",
            )
        })?;
        return Ok(answer);
    }
    // Lỗi nghiệp vụ của relay (400/409/501): giữ nguyên mã HTTP, gói JSON lỗi
    // chuẩn của Bean. `error` của relay là chuỗi tĩnh trong code relay, `detail`
    // là thông điệp tiếng Anh của nó — không vào log để tránh phình.
    let relay: RelayError = serde_json::from_value(payload).unwrap_or(RelayError {
        error: "relay_error".to_string(),
        detail: String::new(),
    });
    let message = if relay.detail.is_empty() {
        format!("relay từ chối: {}", relay.error)
    } else {
        format!("relay từ chối: {}", relay.detail)
    };
    Err(ApiFailure::new(status, "relay_rejected", message))
}
