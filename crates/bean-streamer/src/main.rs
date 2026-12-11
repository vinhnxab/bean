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
use bean_streamer::rtsp::{RtspEndpoint, parse_endpoint};
use bean_streamer::rtsp_client::{CredentialSource, Credentials, RtspClient};
use bean_streamer::session::{self, AudioPump};
use bean_streamer::webrtc::{AudioTrackKind, handle_offer};

const INDEX_HTML: &str = include_str!("../web/index.html");
const CAMERA_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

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

    let state = AppState {
        camera,
        active: Arc::new(tokio::sync::Mutex::new(None)),
    };

    let addr = SocketAddr::new(args.listen, args.port);
    let app = Router::new()
        .route("/", get(index))
        .route("/api/offer", post(offer))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!("Bean Streamer listening at http://{addr}/");
    axum::serve(listener, app).await?;
    Ok(())
}
