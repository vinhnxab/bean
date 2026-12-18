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
//! * **Auto-start (D33.9)**: relay chưa chạy (connect error) thì tự gọi
//!   `streamerctl start` — qua [`StreamerCtl`] của `bean-streamer` để giữ bất
//!   biến "argv cố định, không shell" — poll readiness `/api/live/status` rồi
//!   forward offer lại **đúng một lần**. Endpoint đã auth cookie + guard Origin,
//!   nên một lần bấm "Xem camera" của người dùng chính là sự xác nhận; không có
//!   config tắt vì hành vi này chính là UX mong muốn. Lỗi khác connect (relay
//!   timeout, treo nừng) **không** start lại — start đè có thể giết phiên camera
//!   đang phục vụ.

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use bean_streamer::StreamerCtl;
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use crate::api_types::{
    StreamerAnswerResponse, StreamerCameraInfo, StreamerCamerasResponse, StreamerOfferRequest,
};

use super::{ApiFailure, ApiResult, WebState, require_user};

/// Trần chờ relay trả answer. Relay tự làm RTSP setup + chuẩn bị ICE trong lúc
/// xử lý offer — vài giây trên camera thật; 30s đủ dư mà không giữ slot request
/// vô hạn khi relay treo nửa chừng.
const RELAY_TIMEOUT_SECONDS: u64 = 30;

/// Trần chờ relay sẵn sàng sau khi tự khởi động (`streamerctl start` trả xong
/// vẫn cần systemd vài trăm ms để mở port).
const AUTO_START_READY_TIMEOUT: Duration = Duration::from_secs(10);

/// Nhịp poll readiness khi chờ relay sau auto-start.
const AUTO_START_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Trần ký tự output `streamerctl` đưa vào thông điệp lỗi — giữ ngắn để UI đọc
/// được, cắt theo ranh giới UTF-8 (mục 22.9).
const AUTO_START_DETAIL_CHARS: usize = 400;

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
/// trang Camera là bề mặt người dùng — relay không chạy thì tự khởi động rồi
/// forward lại; không đưa được relay về phục vụ thì 502 có chủ ý.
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

/// `GET /api/streamer/cameras` — danh sách camera đã cấu hình phía relay.
///
/// Đa camera (cameras.toml phía streamer): UI cần danh sách id/name để chọn
/// camera trước khi offer. Chỉ proxy đọc; relay chưa chạy ⇒ 502 có chủ ý
/// (không auto-start ở đây — auto-start là hành vi của offer, danh sách không
/// đáng đánh thức cả dịch vụ).
pub(super) async fn streamer_cameras(
    State(state): State<WebState>,
    jar: CookieJar,
) -> ApiResult<Json<StreamerCamerasResponse>> {
    require_user(&state, &jar).await?;
    let origin = relay_origin(&state);
    let base = format!("{origin}/api/cameras");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(RELAY_TIMEOUT_SECONDS))
        .build()
        .map_err(|_| ApiFailure::internal())?;
    let response = client
        .get(&base)
        .send()
        .await
        .map_err(|error| {
            tracing::warn!(%error, relay = %origin, "relay streamer không phản hồi khi lấy danh sách camera");
            unreachable_failure()
        })?;
    let status = response.status();
    let payload: serde_json::Value = response.json().await.map_err(|error| {
        tracing::warn!(%error, relay = %origin, "relay streamer trả body không phải JSON");
        ApiFailure::new(
            StatusCode::BAD_GATEWAY,
            "relay_invalid_response",
            "relay trả danh sách camera không đọc được",
        )
    })?;
    if !status.is_success() {
        // Lỗi của relay (vd 501 chưa cấu hình camera): giữ nguyên mã, gói chuẩn Bean.
        let relay: RelayError = serde_json::from_value(payload).unwrap_or(RelayError {
            error: "relay_error".to_string(),
            detail: String::new(),
        });
        let message = if relay.detail.is_empty() {
            format!("relay từ chối: {}", relay.error)
        } else {
            format!("relay từ chối: {}", relay.detail)
        };
        return Err(ApiFailure::new(status, "relay_rejected", message));
    }
    // Relay trả `{cameras: [{id, name, active}]}` — chốt schema ở đây để client
    // không bao giờ thấy trường lạ từ tiến trình ngoài lõi.
    #[derive(serde::Deserialize)]
    struct RawCamera {
        id: String,
        name: String,
        #[serde(default)]
        active: bool,
    }
    #[derive(serde::Deserialize)]
    struct RawCameras {
        #[serde(default)]
        cameras: Vec<RawCamera>,
    }
    let raw: RawCameras = serde_json::from_value(payload).map_err(|error| {
        tracing::warn!(%error, relay = %origin, "danh sách camera relay sai schema");
        ApiFailure::new(
            StatusCode::BAD_GATEWAY,
            "relay_invalid_response",
            "relay trả danh sách camera thiếu trường id/name",
        )
    })?;
    Ok(Json(StreamerCamerasResponse {
        cameras: raw
            .cameras
            .into_iter()
            .map(|c| StreamerCameraInfo {
                id: c.id,
                name: c.name,
                active: c.active,
            })
            .collect(),
    }))
}

/// Gửi offer tới relay và diễn giải đáp trả thành answer hoặc lỗi có mã ổn định.
async fn forward_offer(
    state: &WebState,
    request: &StreamerOfferRequest,
) -> Result<StreamerAnswerResponse, ApiFailure> {
    let origin = relay_origin(state);
    let base = format!("{origin}/api/offer");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(RELAY_TIMEOUT_SECONDS))
        .build()
        .map_err(|_| ApiFailure::internal())?;
    let response = match client.post(&base).json(request).send().await {
        Ok(response) => response,
        // Relay chưa chạy (connect error): tự khởi động một lần rồi forward lại.
        Err(error) if should_attempt_auto_start(&error) => {
            tracing::info!(%error, relay = %origin, "relay streamer không nối được — thử tự khởi động");
            ensure_relay_running(state).await.map_err(|detail| {
                tracing::warn!(relay = %origin, detail = %detail, "tự khởi động relay streamer thất bại");
                ApiFailure::new(
                    StatusCode::BAD_GATEWAY,
                    "relay_unreachable",
                    format!(
                        "không khởi động được dịch vụ streamer ({detail}) — nhờ bean chạy \
                         streamerctl status để xem lỗi"
                    ),
                )
            })?;
            tracing::info!(relay = %origin, "relay streamer đã sẵn sàng — gửi lại offer");
            client.post(&base).json(request).send().await.map_err(|error| {
                tracing::warn!(%error, relay = %origin, "relay streamer không phản hồi sau khi start");
                unreachable_failure()
            })?
        }
        Err(error) => {
            tracing::warn!(%error, relay = %origin, "relay streamer không phản hồi");
            return Err(unreachable_failure());
        }
    };
    interpret_response(&origin, response).await
}

/// Lỗi này có đáng để thử tự khởi động relay không — quyết định thuần để test
/// được mà không cần spawn thật.
///
/// Chỉ lỗi **connect** (relay chưa chạy, port đóng): start có cơ hội thành công.
/// Timeout hay lỗi đọc body là dấu hiệu relay đang treo nửa chừng — start lại
/// có thể giết phiên camera đang phục vụ, giữ nguyên 502.
fn should_attempt_auto_start(error: &reqwest::Error) -> bool {
    error.is_connect()
}

/// Map lỗi reqwest ngoài nhánh auto-start thành 502 `relay_unreachable`.
fn unreachable_failure() -> ApiFailure {
    ApiFailure::new(
        StatusCode::BAD_GATEWAY,
        "relay_unreachable",
        "dịch vụ streamer không phản hồi — nhờ bean kiểm tra streamerctl status",
    )
}

/// Đảm bảo relay đang chạy: `streamerctl start` (idempotent — đang chạy thì
/// no-op) rồi poll readiness `GET /api/live/status`. Trả `Err(chi tiết)` khi
/// không đưa được relay về trạng thái phục vụ trong [`AUTO_START_READY_TIMEOUT`].
async fn ensure_relay_running(state: &WebState) -> Result<(), String> {
    let ctl = StreamerCtl::from_config(&state.config.streamer);
    let cancel = CancellationToken::new();
    tracing::info!("auto-start: chạy streamerctl start");
    let output = match ctl.run_with_status(&["start"], &cancel).await {
        Ok((output, true)) => output,
        Ok((output, false)) => {
            return Err(format!(
                "streamerctl start thoát với lỗi — output: {}",
                truncate_chars(&output, AUTO_START_DETAIL_CHARS)
            ));
        }
        Err(error) => return Err(format!("không chạy được streamerctl start: {error}")),
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|error| format!("không tạo được HTTP client probe: {error}"))?;
    wait_for_relay_ready(
        &client,
        &relay_origin(state),
        AUTO_START_READY_TIMEOUT,
        AUTO_START_POLL_INTERVAL,
    )
    .await
    .map_err(|_| {
        format!(
            "relay không sẵn sàng sau khi start — output streamerctl: {}",
            truncate_chars(&output, AUTO_START_DETAIL_CHARS)
        )
    })
}

/// Poll `GET {origin}/api/live/status` tới khi relay trả 2xx hoặc hết hạn.
///
/// Deadline và nhịp poll là tham số để test dùng giá trị nhỏ mà không chờ thật.
/// Probe dùng đúng `[streamer].http` — một nguồn cấu hình duy nhất.
async fn wait_for_relay_ready(
    client: &reqwest::Client,
    origin: &str,
    deadline: Duration,
    interval: Duration,
) -> Result<(), String> {
    let url = format!("{origin}/api/live/status");
    let started = std::time::Instant::now();
    loop {
        if let Ok(response) = client.get(&url).send().await
            && response.status().is_success()
        {
            return Ok(());
        }
        if started.elapsed() >= deadline {
            return Err(format!(
                "relay không sẵn sàng sau {} giây",
                deadline.as_secs()
            ));
        }
        tokio::time::sleep(interval).await;
    }
}

/// Origin HTTP của relay (`http://host:port`) từ `[streamer].http`.
fn relay_origin(state: &WebState) -> String {
    format!(
        "http://{}",
        state.config.streamer.http.trim().trim_end_matches('/')
    )
}

/// Cắt chuỗi ở ranh giới ký tự UTF-8 — cắt theo byte tuỳ ý sẽ panic (mục 22.9).
fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let cut: String = text.chars().take(max_chars).collect();
    format!("{cut}…")
}

/// Diễn giải đáp trả của relay thành answer hoặc lỗi có mã ổn định.
async fn interpret_response(
    origin: &str,
    response: reqwest::Response,
) -> Result<StreamerAnswerResponse, ApiFailure> {
    let status = response.status();
    let payload: serde_json::Value = response.json().await.map_err(|error| {
        tracing::warn!(%error, relay = %origin, "relay streamer trả body không phải JSON");
        ApiFailure::new(
            StatusCode::BAD_GATEWAY,
            "relay_invalid_response",
            "relay trả đáp án không đọc được",
        )
    })?;
    if status.is_success() {
        let answer: StreamerAnswerResponse = serde_json::from_value(payload).map_err(|error| {
            tracing::warn!(%error, relay = %origin, "answer relay thiếu trường type/sdp");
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

#[cfg(test)]
mod tests {
    // Test module: unwrap/expect/panic được phép — cùng quy ước với tests/.
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use wiremock::MockServer;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};

    /// Port chắc chắn đóng: bind rồi drop listener.
    fn closed_port() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    }

    #[tokio::test]
    async fn connect_error_is_eligible_for_auto_start() {
        let port = closed_port();
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let error = client
            .get(format!("http://127.0.0.1:{port}/probe"))
            .send()
            .await
            .expect_err("port đóng phải sinh lỗi");
        assert!(error.is_connect());
        assert!(should_attempt_auto_start(&error));
    }

    #[tokio::test]
    async fn relay_garbage_is_not_eligible_for_auto_start() {
        // Lỗi decode body (relay trả JSON hỏng) không được start lại.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/live/status"))
            .respond_with(ResponseTemplate::new(200).set_body_string("không phải json"))
            .mount(&server)
            .await;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let error = client
            .get(format!("{}/api/live/status", server.uri()))
            .send()
            .await
            .unwrap()
            .json::<serde_json::Value>()
            .await
            .expect_err("body không phải JSON phải sinh lỗi");
        assert!(!should_attempt_auto_start(&error));
    }

    #[tokio::test]
    async fn ready_relay_passes_probe_immediately() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/live/status"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"state": "idle"})),
            )
            .mount(&server)
            .await;
        let client = reqwest::Client::new();
        wait_for_relay_ready(
            &client,
            &server.uri(),
            Duration::from_secs(2),
            Duration::from_millis(20),
        )
        .await
        .expect("relay trả 200 phải được coi là sẵn sàng");
    }

    #[tokio::test]
    async fn probe_times_out_on_closed_port() {
        let port = closed_port();
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(200))
            .build()
            .unwrap();
        let started = std::time::Instant::now();
        let result = wait_for_relay_ready(
            &client,
            &format!("http://127.0.0.1:{port}"),
            Duration::from_millis(300),
            Duration::from_millis(50),
        )
        .await;
        assert!(result.is_err(), "port đóng phải hết hạn");
        // Không được treo quá deadline một cách vô tỉ (deadline 300ms + margin).
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "probe phải trả về gần đúng deadline, không treo"
        );
    }

    #[test]
    fn truncate_chars_respects_utf8_boundary() {
        assert_eq!(truncate_chars("xin chào", 20), "xin chào");
        assert_eq!(truncate_chars("tiếng việt có dấu", 6), "tiếng …");
        // Cắt đúng số ký tự (kèm dấu … báo hiệu đã cắt), không panic với emoji.
        assert_eq!(truncate_chars("ab🎉cd", 3), "ab🎉…");
        assert_eq!(truncate_chars("", 5), "");
    }
}
