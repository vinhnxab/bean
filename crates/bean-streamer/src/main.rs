use std::future::Future;
use std::net::{IpAddr, SocketAddr};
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
    about = "Local-first RTSP H.264 -> WebRTC relay (one camera, one peer)"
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
    #[arg(long)]
    rtsp_url: Option<String>,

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
    camera: Option<Arc<CameraConfig>>,
    active: Arc<tokio::sync::Mutex<Option<String>>>,
    /// Trạng thái livestream (chia sẻ giữa task pump và tool agent).
    live: Arc<LiveManager>,
    /// URL RTMPS đích (kèm stream key, đọc từ env `BEAN_LIVE_TIKTOK_RTMP_URL`).
    live_rtmp_url: Option<String>,
    /// Trần chờ frame video đầu tiên (giây, env `BEAN_LIVE_PUSH_TIMEOUT_SECONDS`).
    live_push_timeout: u64,
}

struct CameraConfig {
    endpoint: RtspEndpoint,
    username: Option<String>,
    password: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OfferRequest {
    sdp: String,
    #[serde(rename = "type")]
    sdp_type: String,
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

enum StartError {
    Offer(String),
    Camera(String),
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

    let Some(camera) = state.camera.clone() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            Json(ApiError {
                error: "media_pipeline_unavailable",
                detail: "No --rtsp-url was configured; start bean-streamer with a camera URL to enable video."
                    .to_owned(),
            }),
        )
            .into_response();
    };

    // One peer at a time: reserve the slot before touching camera or SDP.
    let run_id = format!(
        "run-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    {
        let mut active = state.active.lock().await;
        if active.is_some() {
            return (
                StatusCode::CONFLICT,
                Json(ApiError {
                    error: "session_active",
                    detail: "A stream session is already active (one peer at a time); close the browser tab first."
                        .to_owned(),
                }),
            )
                .into_response();
        }
        *active = Some(run_id.clone());
    }

    match start_session(&state, &camera, &offer.sdp, &run_id).await {
        Ok(answer_sdp) => (
            StatusCode::OK,
            Json(AnswerResponse {
                sdp_type: "answer",
                sdp: answer_sdp,
            }),
        )
            .into_response(),
        Err(StartError::Offer(detail)) => {
            release(&state, &run_id).await;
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
            release(&state, &run_id).await;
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

async fn release(state: &AppState, run_id: &str) {
    let mut active = state.active.lock().await;
    if active.as_deref() == Some(run_id) {
        *active = None;
    }
}

async fn start_session(
    state: &AppState,
    camera: &CameraConfig,
    offer_sdp: &str,
    run_id: &str,
) -> Result<String, StartError> {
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
    let cleanup_run_id = run_id.to_owned();
    tokio::spawn(async move {
        session::pump(stream, track, audio_pump, pc.clone(), closed).await;
        let _ = pc.close().await;
        let mut active = active.lock().await;
        if active.as_deref() == Some(cleanup_run_id.as_str()) {
            *active = None;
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

    let args = Args::parse();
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

    let camera = match &args.rtsp_url {
        Some(url) => {
            let endpoint =
                parse_endpoint(url).map_err(|m| anyhow::anyhow!("invalid --rtsp-url: {m}"))?;
            // SSRF guardrail: only cameras on private/loopback networks.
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

            let password = match &args.password_env {
                Some(var) => match std::env::var(var) {
                    Ok(pw) if !pw.is_empty() => Some(pw),
                    Ok(_) | Err(std::env::VarError::NotPresent) => {
                        warn!(
                            "camera password env {var} is unset or empty; per-challenge stdin prompts \"
                            \"will be used, which cannot work unattended (no tty under systemd)"
                        );
                        None
                    }
                    Err(e) => anyhow::bail!("camera password env {var} is not readable: {e}"),
                },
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
            Some(Arc::new(CameraConfig {
                endpoint,
                username: args.username.clone(),
                password,
            }))
        }
        None => {
            if args.password_env.is_some() {
                warn!("--password-env is set but no --rtsp-url; the variable will not be used");
            }
            None
        }
    };

    let live_rtmp_url = std::env::var("BEAN_LIVE_TIKTOK_RTMP_URL")
        .ok()
        .filter(|u| !u.is_empty());
    if live_rtmp_url.is_none() {
        info!("BEAN_LIVE_TIKTOK_RTMP_URL chưa đặt — livestream tắt (401/501 cho /api/live/offer)");
    }
    let live_push_timeout = std::env::var("BEAN_LIVE_PUSH_TIMEOUT_SECONDS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(DEFAULT_LIVE_PUSH_TIMEOUT_SECONDS);

    let state = AppState {
        camera,
        active: Arc::new(tokio::sync::Mutex::new(None)),
        live: Arc::new(LiveManager::new()),
        live_rtmp_url,
        live_push_timeout,
    };

    let addr = SocketAddr::new(args.listen, args.port);
    let app = Router::new()
        .route("/", get(index))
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
