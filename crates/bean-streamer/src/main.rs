use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use clap::Parser;
use log::{info, warn};
use serde::{Deserialize, Serialize};

use bean_streamer::audio::{AudioIngest, SdpAudioCodec, ingest_for_codec};
mod credentials;
use bean_streamer::cameras::{CameraConfig, CameraHandle, parse_cameras_file, resolve_camera_with};
use bean_streamer::live::{LiveConfig, LiveManager, LiveState, handle_offer as live_handle_offer};
use bean_streamer::rtsp::{RtspEndpoint, parse_endpoint};
use bean_streamer::rtsp_client::{CredentialSource, Credentials, RtspClient};
use bean_streamer::session::{self, AudioPump};
use bean_streamer::webrtc::{AudioTrackKind, handle_offer};

const INDEX_HTML: &str = include_str!("../web/index.html");
const CAMERA_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Trần chờ frame video đầu tiên của livestream (giây). bean-streamer không đọc
/// bean.toml — chỉnh qua env `BEAN_LIVE_PUSH_TIMEOUT_SECONDS`; quá hạn coi phiên
/// lỗi (peer kết nối được nhưng không gửi frame thường là capture bị treo).
const DEFAULT_LIVE_PUSH_TIMEOUT_SECONDS: u64 = 30;

#[derive(Debug, Parser)]
#[command(
    version,
    about = "Local-first RTSP H.264 -> WebRTC relay (multi-camera, one peer per camera)"
)]
struct Args {
    /// Address to listen on. Defaults to loopback only.
    #[arg(long, default_value = "127.0.0.1")]
    listen: IpAddr,

    /// TCP port for the HTTP server (page + /api/offer).
    #[arg(long, default_value = "8765")]
    port: u16,

    /// Required for any non-loopback bind. LAN access is unauthenticated; do not expose publicly.
    #[arg(long)]
    allow_lan: bool,

    /// rtsp:// URL of an authorized camera on a private/loopback network.
    /// Omit to run without media: /api/offer then fails closed with HTTP 501.
    /// Legacy single-camera mode; the camera gets the implicit id "default".
    /// Ignored when --cameras-file is given.
    #[arg(long)]
    rtsp_url: Option<String>,

    /// TOML file listing cameras ([[cameras]] with id/name/url/username/
    /// password_env — passwords are referenced by env-var name, never stored).
    /// Missing file is a warning, not an error (systemd keeps retrying; the
    /// relay serves 501 until the file exists and the service restarts).
    #[arg(long, value_name = "FILE")]
    cameras_file: Option<PathBuf>,
    /// Bean secret store. Only streamer credentials are resolved.
    #[arg(long)]
    secrets_file: Option<PathBuf>,
    /// Temporary fallback for existing NAME=value installations.
    #[arg(long)]
    legacy_env_file: Option<PathBuf>,

    /// Camera username. With --password-env the streamer never prompts.
    #[arg(long)]
    username: Option<String>,

    /// Name of an environment variable holding the camera password (read once
    /// at startup, never logged). Required for unattended runs: per-challenge
    /// stdin prompts block /api/offer responses and starve ICE, and have no tty
    /// under systemd.
    #[arg(long)]
    password_env: Option<String>,
}

#[derive(Clone)]
struct AppState {
    /// Danh sách camera sẵn sàng phục vụ (rỗng ⇒ /api/offer 501 fail-closed).
    cameras: Arc<Vec<CameraHandle>>,
    /// Camera id -> run_id đang chiếm slot: mỗi camera một phiên đồng thời,
    /// các camera khác nhau độc lập (camera lạ ⇒ 404, trùng camera ⇒ 409).
    active: Arc<tokio::sync::Mutex<HashMap<String, String>>>,
    /// Trạng thái livestream (chia sẻ giữa task pump và tool agent).
    live: Arc<LiveManager>,
    /// URL RTMPS đích (kèm stream key, đọc từ env `BEAN_LIVE_TIKTOK_RTMP_URL`).
    live_rtmp_url: Option<String>,
    /// Trần chờ frame video đầu tiên (giây, env `BEAN_LIVE_PUSH_TIMEOUT_SECONDS`).
    live_push_timeout: u64,
}

#[derive(Debug, Deserialize)]
struct OfferRequest {
    sdp: String,
    #[serde(rename = "type")]
    sdp_type: String,
    /// Camera muốn xem (`id` trong cameras.toml). Bỏ trống ⇒ camera đầu tiên —
    /// giữ trang gốc của relay (`web/index.html`) chạy được mà không cần sửa.
    #[serde(default)]
    camera: Option<String>,
}

/// SDP offer từ trình duyệt livestream (sendonly video).
#[derive(Debug, Deserialize)]
struct LiveOfferRequest {
    sdp: String,
    #[serde(rename = "type")]
    sdp_type: String,
}

#[derive(Debug, Serialize)]
struct LiveAnswerResponse {
    #[serde(rename = "type")]
    sdp_type: &'static str,
    sdp: String,
}

#[derive(Debug, Serialize)]
struct AnswerResponse {
    #[serde(rename = "type")]
    sdp_type: &'static str,
    sdp: String,
}

#[derive(Debug, Serialize)]
struct ApiError {
    error: &'static str,
    detail: String,
}

async fn index() -> Html<&'static str> {
    Html(INDEX_HTML)
}

/// Thông tin một camera cho `GET /api/cameras` (UI Bean và trang gốc hiển thị).
#[derive(Debug, Serialize)]
struct CameraInfo {
    id: String,
    name: String,
    active: bool,
}

#[derive(Debug, Serialize)]
struct CamerasResponse {
    cameras: Vec<CameraInfo>,
}

/// `GET /api/cameras` — danh sách camera đã cấu hình + camera nào đang phục vụ.
async fn list_cameras(State(state): State<AppState>) -> Json<CamerasResponse> {
    let active = state.active.lock().await;
    Json(CamerasResponse {
        cameras: state
            .cameras
            .iter()
            .map(|camera| CameraInfo {
                id: camera.id.clone(),
                name: camera.name.clone(),
                active: active.contains_key(&camera.id),
            })
            .collect(),
    })
}

enum StartError {
    Offer(String),
    Camera(String),
}

/// SSRF guardrail: camera phải nằm trên mạng riêng/loopback (kèm dải CGNAT của
/// VPN wireguard-style). Là guardrail, không phải SSRF defense đầy đủ.
async fn check_camera_network(endpoint: &RtspEndpoint) -> anyhow::Result<()> {
    let resolved = tokio::net::lookup_host((endpoint.host.as_str(), endpoint.port))
        .await
        .map_err(|e| anyhow::anyhow!("could not resolve camera host: {e}"))?;
    if !resolved
        .into_iter()
        .any(|addr| bean_streamer::rtsp::is_private_or_loopback_ip(addr.ip()))
    {
        anyhow::bail!(
            "camera host resolves only to public addresses; refusing (private/loopback cameras only)"
        );
    }
    Ok(())
}

async fn offer(State(state): State<AppState>, Json(offer): Json<OfferRequest>) -> Response {
    if offer.sdp_type != "offer" || offer.sdp.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiError {
                error: "invalid_offer",
                detail: "Expected a non-empty WebRTC SDP offer.".to_owned(),
            }),
        )
            .into_response();
    }

    if state.cameras.is_empty() {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(ApiError {
                error: "media_pipeline_unavailable",
                detail: "No cameras configured; add [[cameras]] entries to the cameras file (or the legacy --rtsp-url) and restart bean-streamer."
                    .to_owned(),
            }),
        )
            .into_response();
    }
    let camera = match offer.camera.as_deref() {
        Some(id) => state.cameras.iter().find(|c| c.id == id),
        // Không chỉ định camera: lấy camera đầu tiên (trang gốc của relay).
        None => state.cameras.first(),
    };
    let Some(camera) = camera else {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiError {
                error: "camera_not_found",
                detail: "No camera with this id; GET /api/cameras returns the configured list."
                    .to_owned(),
            }),
        )
            .into_response();
    };

    // One peer per camera: reserve that camera's slot before touching it or the SDP.
    let run_id = format!(
        "run-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    {
        let mut active = state.active.lock().await;
        if active.contains_key(&camera.id) {
            return (
                StatusCode::CONFLICT,
                Json(ApiError {
                    error: "session_active",
                    detail: format!(
                        "Camera '{}' is already streaming to another peer (one peer per camera); close that tab first.",
                        camera.id
                    ),
                }),
            )
                .into_response();
        }
        active.insert(camera.id.clone(), run_id.clone());
    }

    match start_session(&state, camera, &offer.sdp, &run_id).await {
        Ok(answer_sdp) => (
            StatusCode::OK,
            Json(AnswerResponse {
                sdp_type: "answer",
                sdp: answer_sdp,
            }),
        )
            .into_response(),
        Err(StartError::Offer(detail)) => {
            release(&state, &camera.id, &run_id).await;
            (
                StatusCode::BAD_REQUEST,
                Json(ApiError {
                    error: "invalid_offer",
                    detail,
                }),
            )
                .into_response()
        }
        Err(StartError::Camera(detail)) => {
            release(&state, &camera.id, &run_id).await;
            (
                StatusCode::BAD_GATEWAY,
                Json(ApiError {
                    error: "camera_unavailable",
                    detail,
                }),
            )
                .into_response()
        }
    }
}

/// `POST /api/live/offer` — negotiate WebRTC ingest từ trình duyệt (sendonly),
/// trả answer; spawn ffmpeg push RTMPS theo `live_rtmp_url`.
async fn live_offer(
    State(state): State<AppState>,
    Json(offer): Json<LiveOfferRequest>,
) -> Response {
    if offer.sdp_type != "offer" || offer.sdp.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiError {
                error: "invalid_offer",
                detail: "cần SDP offer không rỗng (type = \"offer\")".to_owned(),
            }),
        )
            .into_response();
    }
    let Some(rtmp_url) = &state.live_rtmp_url else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(ApiError {
                error: "live_not_configured",
                detail: "chưa đặt BEAN_LIVE_TIKTOK_RTMP_URL; livestream không hoạt động".to_owned(),
            }),
        )
            .into_response();
    };
    let cfg = LiveConfig {
        rtmp_url: rtmp_url.clone(),
        push_timeout: Duration::from_secs(state.live_push_timeout),
    };
    match live_handle_offer(&offer.sdp, &state.live, &cfg).await {
        Ok(answer_sdp) => (
            StatusCode::OK,
            Json(LiveAnswerResponse {
                sdp_type: "answer",
                sdp: answer_sdp,
            }),
        )
            .into_response(),
        Err(e) => {
            let status = if e.to_string().contains("đã có livestream khác") {
                StatusCode::CONFLICT
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            (
                status,
                Json(ApiError {
                    error: if status == StatusCode::CONFLICT {
                        "live_busy"
                    } else {
                        "live_offer_failed"
                    },
                    detail: format!("{e:#}"),
                }),
            )
                .into_response()
        }
    }
}

/// Trả trạng thái livestream hiện tại (Idle / Streaming / Error) và lỗi cuối.
async fn live_status(State(state): State<AppState>) -> Response {
    let st = state.live.state().await;
    let last_err = state.live.last_error().await;
    (
        StatusCode::OK,
        Json(LiveStatusResponse {
            state: match st {
                LiveState::Idle => "idle".to_owned(),
                LiveState::Streaming => "streaming".to_owned(),
                LiveState::Error => "error".to_owned(),
            },
            last_error: last_err,
            rtmp_configured: state.live_rtmp_url.is_some(),
            frames_sent: state.live.frames_sent().await,
            keyframes_sent: state.live.keyframes_sent().await,
            ffmpeg_error: state.live.ffmpeg_error().await,
        }),
    )
        .into_response()
}

/// Điều khiển livestream: `stop` để ngắt peer và dừng ffmpeg.
/// `start` chưa hỗ trợ qua tool — bắt buộc phải qua SDP offer từ trình duyệt.
async fn live_control(
    State(state): State<AppState>,
    Json(req): Json<LiveControlRequest>,
) -> Response {
    match req.action.as_str() {
        "stop" => {
            state.live.stop().await;
            (
                StatusCode::OK,
                Json(LiveControlResponse {
                    ok: true,
                    message: "livestream đã dừng".to_owned(),
                }),
            )
                .into_response()
        }
        "start" => (
            StatusCode::NOT_IMPLEMENTED,
            Json(ApiError {
                error: "not_implemented",
                detail: "start livestream cần SDP offer từ trình duyệt qua POST /api/live/offer"
                    .to_owned(),
            }),
        )
            .into_response(),
        _ => (
            StatusCode::BAD_REQUEST,
            Json(ApiError {
                error: "invalid_action",
                detail: format!("hành động không hỗ trợ: `{}`", req.action),
            }),
        )
            .into_response(),
    }
}

/// Trả về trạng thái livestream.
#[derive(Debug, Serialize)]
struct LiveStatusResponse {
    state: String,
    last_error: Option<String>,
    rtmp_configured: bool,
    frames_sent: u64,
    keyframes_sent: u64,
    /// Lỗi ffmpeg (đã redact, không chứa stream key/URL).
    ffmpeg_error: Option<String>,
}

/// Yêu cầu điều khiển livestream.
#[derive(Debug, Deserialize)]
struct LiveControlRequest {
    action: String,
}

/// Phản hồi điều khiển livestream.
#[derive(Debug, Serialize)]
struct LiveControlResponse {
    ok: bool,
    message: String,
}

async fn release(state: &AppState, camera_id: &str, run_id: &str) {
    let mut active = state.active.lock().await;
    if active.get(camera_id).map(String::as_str) == Some(run_id) {
        active.remove(camera_id);
    }
}

async fn start_session(
    state: &AppState,
    camera: &CameraHandle,
    offer_sdp: &str,
    run_id: &str,
) -> Result<String, StartError> {
    let camera_id = camera.id.clone();
    let camera = &camera.config;
    // Camera first: the negotiated audio codec decides what the WebRTC answer
    // announces, so the RTSP handshake must happen before the offer is applied.
    // (On an offer error after this point the TCP connection is simply dropped;
    // the camera times the session out on its own.)
    let source: Box<dyn CredentialSource> = match (&camera.username, &camera.password) {
        (Some(username), Some(password)) => Box::new(PreparedCredentialSource {
            username: username.clone(),
            password: password.clone(),
        }),
        _ => Box::new(StdinCredentialSource {
            fixed_username: camera.username.clone(),
        }),
    };
    let connect = tokio::time::timeout(
        CAMERA_CONNECT_TIMEOUT,
        RtspClient::connect(&camera.endpoint),
    )
    .await;
    let mut client = match connect {
        Ok(Ok(client)) => client,
        Ok(Err(e)) => return Err(StartError::Camera(format!("camera connection failed: {e}"))),
        Err(_) => return Err(StartError::Camera("camera connection timed out".to_owned())),
    };

    let negotiated = match client.handshake(&*source).await {
        Ok(negotiated) => negotiated,
        Err(e) => return Err(StartError::Camera(format!("camera handshake failed: {e}"))),
    };

    // What the camera speaks maps onto what the answer announces; AAC is
    // transcoded to PCMA below, so it announces PCMA too.
    let audio_kind =
        negotiated
            .audio
            .as_ref()
            .map(|negotiated_audio| match negotiated_audio.track.codec {
                SdpAudioCodec::Pcmu => AudioTrackKind::Pcmu,
                SdpAudioCodec::Pcma | SdpAudioCodec::Aac { .. } => AudioTrackKind::Pcma,
                SdpAudioCodec::Opus => AudioTrackKind::Opus,
            });

    let answer = handle_offer(offer_sdp, audio_kind)
        .await
        .map_err(|e| StartError::Offer(format!("could not process the SDP offer: {e}")))?;

    // The audio pump exists only when both sides agreed on an audio track; if
    // the ingest cannot be built the session continues video-only.
    let audio_pump = match (&negotiated.audio, &answer.audio_track) {
        (Some(negotiated_audio), Some(audio_track)) => {
            match ingest_for_codec(&negotiated_audio.track.codec) {
                Ok(ingest) => Some(AudioPump::new(
                    audio_track.clone(),
                    ingest.unwrap_or(AudioIngest::PassThrough),
                    negotiated_audio.track.payload_type,
                    negotiated_audio.track.clock_rate,
                    matches!(negotiated_audio.track.codec, SdpAudioCodec::Opus),
                )),
                Err(e) => {
                    warn!("audio ingest unavailable, continuing video-only: {e}");
                    None
                }
            }
        }
        _ => None,
    };

    let audio_channel = negotiated
        .audio
        .as_ref()
        .map(|negotiated_audio| negotiated_audio.rtp_channel);
    let (stream, reader_task) = client.into_play_stream(audio_channel);
    let pc = answer.pc.clone();
    let track = answer.track.clone();
    let closed = answer.closed.clone();
    let active = state.active.clone();
    let cleanup_camera_id = camera_id;
    let cleanup_run_id = run_id.to_owned();
    tokio::spawn(async move {
        session::pump(stream, track, audio_pump, pc.clone(), closed).await;
        let _ = pc.close().await;
        let mut active = active.lock().await;
        if active.get(&cleanup_camera_id).map(String::as_str) == Some(cleanup_run_id.as_str()) {
            active.remove(&cleanup_camera_id);
        }
    });
    drop(reader_task); // ends on its own when the socket closes or the channel breaks
    Ok(answer.answer_sdp)
}

/// Credentials resolved once at startup (--password-env). Never prompts: a
/// per-challenge stdin read inside request handling blocks the /api/offer
/// response until ICE starves, and has no tty under systemd.
struct PreparedCredentialSource {
    username: String,
    password: String,
}

impl CredentialSource for PreparedCredentialSource {
    fn credentials(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<Credentials, String>> + Send + '_>> {
        let username = self.username.clone();
        let password = self.password.clone();
        Box::pin(async move { Ok(Credentials::new(username, password)) })
    }
}

/// Prompts for camera credentials on the terminal when the camera challenges us.
/// The password is read hidden via rpassword inside spawn_blocking.
struct StdinCredentialSource {
    fixed_username: Option<String>,
}

impl CredentialSource for StdinCredentialSource {
    fn credentials(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<Credentials, String>> + Send + '_>> {
        let fixed_username = self.fixed_username.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let username = match fixed_username {
                    Some(username) => username,
                    None => {
                        eprint!("Camera username: ");
                        use std::io::Write as _;
                        let _ = std::io::stderr().flush();
                        let mut line = String::new();
                        if matches!(std::io::stdin().read_line(&mut line), Ok(0)) {
                            return Err("no username entered".to_owned());
                        }
                        line.trim().to_owned()
                    }
                };
                if username.is_empty() {
                    return Err("empty username".to_owned());
                }
                let password = rpassword::prompt_password("Camera password (input hidden): ")
                    .map_err(|e| format!("password prompt failed: {e}"))?;
                if password.is_empty() {
                    return Err("empty password".to_owned());
                }
                Ok(Credentials::new(username, password))
            })
            .await
            .map_err(|e| format!("credential prompt failed: {e}"))?
        })
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Surface webrtc-ice/rs internal diagnostics (mDNS discovery failures,
    // candidate pair churn) that are invisible without a logger installed.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let mut args = Args::parse();
    let credentials = credentials::Credentials::load(
        args.secrets_file.as_deref(),
        args.legacy_env_file.as_deref(),
    )?;
    if args.legacy_env_file.is_some() {
        args.rtsp_url = args
            .rtsp_url
            .or_else(|| credentials.legacy_setting("BEAN_STREAMER_RTSP_URL"));
        args.username = args
            .username
            .or_else(|| credentials.legacy_setting("BEAN_STREAMER_USERNAME"));
    }
    let loopback = args.listen.is_loopback();
    if !loopback && !args.allow_lan {
        anyhow::bail!(
            "refusing non-loopback bind; pass --allow-lan to opt in (still do not expose to the Internet)"
        );
    }
    if !loopback {
        warn!(
            "listening on a non-loopback interface without authentication. Restrict this to a trusted LAN; never expose it to the Internet."
        );
    }

    // Danh sách camera: --cameras-file (đa camera) thắng --rtsp-url (cũ, một
    // camera với id "default") NHƯNG chỉ khi file cho ra ít nhất một camera —
    // file chưa tồn tại hay rỗng thì rơi về legacy, cài đặt cũ không bao giờ vỡ.
    // Camera trong file lỗi (env thiếu, DNS public) chỉ bị warn + bỏ qua — một
    // camera hỏng không được làm chết relay.
    let mut cameras: Vec<CameraHandle> = Vec::new();
    if let Some(cameras_file) = &args.cameras_file {
        match std::fs::read_to_string(cameras_file) {
            Ok(text) => {
                let entries = parse_cameras_file(&text)
                    .map_err(|e| anyhow::anyhow!("{}: {e}", cameras_file.display()))?;
                for entry in entries {
                    match resolve_camera_with(&entry, &|name| credentials.camera(name)) {
                        Ok(handle) => {
                            if let Err(e) = check_camera_network(&handle.config.endpoint).await {
                                warn!("camera '{}' skipped: {e}", entry.id);
                            } else {
                                info!(
                                    "camera '{}' configured: rtsp://{}:{}{}",
                                    entry.id,
                                    handle.config.endpoint.host,
                                    handle.config.endpoint.port,
                                    handle.config.endpoint.path_and_query
                                );
                                cameras.push(handle);
                            }
                        }
                        Err(e) => warn!("{e}"),
                    }
                }
                if !cameras.is_empty() {
                    if args.rtsp_url.is_some() {
                        warn!(
                            "both --cameras-file and --rtsp-url given; --cameras-file ({} camera(s)) wins",
                            cameras.len()
                        );
                    }
                    info!(
                        "{} usable camera(s) from {}",
                        cameras.len(),
                        cameras_file.display()
                    );
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                warn!(
                    "cameras file {} not found; falling back to legacy --rtsp-url if given",
                    cameras_file.display()
                );
            }
            Err(e) => anyhow::bail!("cannot read {}: {e}", cameras_file.display()),
        }
    }
    if cameras.is_empty() {
        if let Some(url) = &args.rtsp_url {
            let endpoint =
                parse_endpoint(url).map_err(|m| anyhow::anyhow!("invalid --rtsp-url: {m}"))?;
            // SSRF guardrail: only cameras on private/loopback networks.
            check_camera_network(&endpoint).await?;

            let password = match &args.password_env {
                Some(var) => credentials.camera(var),
                // Interactive one-shot prompt so a manual run still works
                // without --password-env. Empty input defers to per-challenge
                // prompts (e.g. cameras without authentication).
                None => {
                    info!(
                        "camera password not provided via --password-env; prompting once (empty to skip)"
                    );
                    tokio::task::spawn_blocking(|| {
                        rpassword::prompt_password(
                            "Camera password (input hidden, empty to skip): ",
                        )
                        .ok()
                        .map(|pw| pw.trim_end_matches(['\n', '\r']).to_owned())
                        .filter(|pw| !pw.is_empty())
                    })
                    .await
                    .map_err(|e| anyhow::anyhow!("password prompt failed: {e}"))?
                }
            };
            if password.is_some() && args.username.is_none() {
                anyhow::bail!(
                    "camera password provided (--password-env or prompt) but no --username; \"
                    \"digest authentication needs both"
                );
            }
            match (&password, &args.username) {
                (Some(_), Some(_)) => info!(
                    "camera configured: rtsp://{}:{}{} (credentials prepared at startup)",
                    endpoint.host, endpoint.port, endpoint.path_and_query
                ),
                _ => info!(
                    "camera configured: rtsp://{}:{}{} (credentials prompted privately if required)",
                    endpoint.host, endpoint.port, endpoint.path_and_query
                ),
            }
            cameras.push(CameraHandle {
                // Legacy mode: một camera duy nhất với id cố định; offer không
                // chỉ định `camera` cũng rơi vào đây (nó là camera đầu tiên).
                id: "default".to_owned(),
                name: "Camera".to_owned(),
                config: CameraConfig {
                    endpoint,
                    username: args.username.clone(),
                    password,
                },
            });
        } else if args.password_env.is_some() {
            warn!(
                "--password-env is set but no --rtsp-url/--cameras-file; the variable will not be used"
            );
        }
    }

    let live_rtmp_url = credentials.live_url();
    drop(credentials);
    if live_rtmp_url.is_none() {
        info!("BEAN_LIVE_TIKTOK_RTMP_URL chưa đặt — livestream tắt (401/501 cho /api/live/offer)");
    }
    let live_push_timeout = std::env::var("BEAN_LIVE_PUSH_TIMEOUT_SECONDS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(DEFAULT_LIVE_PUSH_TIMEOUT_SECONDS);

    let state = AppState {
        cameras: Arc::new(cameras),
        active: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        live: Arc::new(LiveManager::new()),
        live_rtmp_url,
        live_push_timeout,
    };

    let addr = SocketAddr::new(args.listen, args.port);
    let app = Router::new()
        .route("/", get(index))
        .route("/api/cameras", get(list_cameras))
        .route("/api/offer", post(offer))
        .route("/api/live/offer", post(live_offer))
        .route("/api/live/status", get(live_status))
        .route("/api/live/control", post(live_control))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!("Bean Streamer listening at http://{addr}/");
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    fn test_state(cameras: Vec<CameraHandle>) -> AppState {
        AppState {
            cameras: Arc::new(cameras),
            active: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            live: Arc::new(LiveManager::new()),
            live_rtmp_url: None,
            live_push_timeout: DEFAULT_LIVE_PUSH_TIMEOUT_SECONDS,
        }
    }

    fn lan_camera(id: &str) -> CameraHandle {
        // Dùng cổng loopback chưa có tiến trình lắng nghe để kết nối RTSP luôn
        // trả ConnectionRefused tức thì, không chạm mạng LAN thật (và không treo
        // StdinCredentialSource nếu trên LAN có camera thật tại IP cố định).
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        bean_streamer::cameras::resolve_camera(&bean_streamer::cameras::CameraEntry {
            id: id.to_owned(),
            name: id.to_owned(),
            url: format!("rtsp://127.0.0.1:{port}/live"),
            username: None,
            password_env: None,
        })
        .unwrap()
    }

    fn offer_request(camera: Option<&str>) -> OfferRequest {
        OfferRequest {
            sdp_type: "offer".to_owned(),
            sdp: "v=0\r\nm=video 0 UDP/TLS/RTP/SAVPF 96\r\n".to_owned(),
            camera: camera.map(str::to_owned),
        }
    }

    #[tokio::test]
    async fn offer_fails_closed_without_cameras() {
        let response = offer(State(test_state(vec![])), Json(offer_request(None))).await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    }

    #[tokio::test]
    async fn offer_unknown_camera_is_404_not_camera_connect() {
        // Camera lạ phải 404 TRƯỚC khi đụng tới slot hay kết nối RTSP.
        let state = test_state(vec![lan_camera("cua-truoc")]);
        let response = offer(State(state), Json(offer_request(Some("khac")))).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn offer_without_camera_id_takes_first_camera() {
        // Không chỉ định camera (trang gốc của relay) ⇒ camera đầu tiên — ở đây
        // nó chiếm slot rồi mới thất bại ở kết nối camera (không có camera thật);
        // quan trọng là KHÔNG phải 404/501: routing phải chọn được camera.
        let state = test_state(vec![lan_camera("cua-truoc"), lan_camera("som-ngoai")]);
        let response = offer(State(state.clone()), Json(offer_request(None))).await;
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        let active = state.active.lock().await;
        assert!(active.is_empty(), "slot phải được nhả sau khi camera lỗi");
    }

    #[tokio::test]
    async fn offer_same_camera_twice_is_409_but_other_camera_is_free() {
        let state = test_state(vec![lan_camera("cua-truoc"), lan_camera("som-ngoai")]);
        state
            .active
            .lock()
            .await
            .insert("cua-truoc".to_owned(), "run-1".to_owned());
        let busy = offer(State(state.clone()), Json(offer_request(Some("cua-truoc")))).await;
        assert_eq!(busy.status(), StatusCode::CONFLICT);
        // Camera khác phải vẫn xem được (một slot MỖI camera, không phải toàn cục).
        let other = offer(State(state.clone()), Json(offer_request(Some("som-ngoai")))).await;
        assert_eq!(other.status(), StatusCode::BAD_GATEWAY);
        let active = state.active.lock().await;
        assert_eq!(active.get("cua-truoc").map(String::as_str), Some("run-1"));
        assert!(
            !active.contains_key("som-ngoai"),
            "lỗi camera phải nhả slot"
        );
    }

    #[tokio::test]
    async fn list_cameras_reports_active_flag() {
        let state = test_state(vec![lan_camera("cua-truoc"), lan_camera("som-ngoai")]);
        state
            .active
            .lock()
            .await
            .insert("som-ngoai".to_owned(), "run-1".to_owned());
        let Json(CamerasResponse { cameras }) = list_cameras(State(state)).await;
        assert_eq!(cameras.len(), 2);
        assert_eq!(cameras[0].id, "cua-truoc");
        assert!(!cameras[0].active);
        assert_eq!(cameras[1].id, "som-ngoai");
        assert!(cameras[1].active);
    }

    #[test]
    fn list_cameras_keeps_configured_order() {
        // Đơn giản hoá assert ở trên: camera trả về theo thứ tự cấu hình, dùng
        // id làm định danh ổn định cho UI.
        let state = test_state(vec![lan_camera("a"), lan_camera("b")]);
        let ids: Vec<String> = state.cameras.iter().map(|c| c.id.clone()).collect();
        assert_eq!(ids, vec!["a".to_owned(), "b".to_owned()]);
    }
}
