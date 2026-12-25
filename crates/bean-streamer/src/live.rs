//! Live stream ingest — trình duyệt gửi video H.264 qua WebRTC `sendonly`
//! (webcam / quay màn hình), bean-streamer depacketize RFC 6184 -> Annex B
//! rồi pipe vào `ffmpeg` push RTMPS lên nền tảng xã hội (TikTok đầu tiên, D34).
//!
//! # Ranh giới v1 (M36)
//!
//! * **Video**: depacketize Single NAL Unit + FU-A + STAP-A, ghi Annex B vào stdin
//!   ffmpeg, **re-encode libx264** (phương án B, 2026-12-25): gửi PLI mỗi 2s bị
//!   Chrome bỏ qua → keyframe đầu vào thưa ~40s, YouTube cảnh báo buffering.
//!   ffmpeg tự chốt đầu ra: GOP 2s (`-g 60`), 30fps, 2,5 Mbps — đầu vào chỉ là
//!   nguồn, không kiểm soát được GOP khi pass-through.
//! * **Audio**: micro trình duyệt (Opus RTP qua UDP loopback theo SDP, M36.2) khi
//!   có track audio; không có thì ffmpeg thêm `anullsrc` stereo 44.1kHz (YouTube
//!   bắt buộc phải có audio track).
//! * Một stream tại một thời điểm (một peer WebRTC), trạng thái `LiveState`.
//! * `rtmp_url` + stream key truyền từ ngoài (bean-web đọc secret `secrets.env`,
//!   không bao giờ vào log/response/audit).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context;
use log::{error, info, warn};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UdpSocket;
use tokio::process::Command;
use tokio::sync::{Mutex, watch};
use webrtc::api::APIBuilder;
use webrtc::api::media_engine::MediaEngine;
use webrtc::api::setting_engine::SettingEngine;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::rtcp::payload_feedbacks::picture_loss_indication::PictureLossIndication;
use webrtc::rtcp::payload_feedbacks::receiver_estimated_maximum_bitrate::ReceiverEstimatedMaximumBitrate;
use webrtc::rtp_transceiver::rtp_codec::RTPCodecType;
use webrtc::util::marshal::{Marshal, MarshalSize};

use crate::h264::H264Depacketizer;
use crate::rtp_h264::RtpHeader;

/// SSRC ảo của bean-streamer khi gửi RTCP REMB — Chrome chỉ đọc `bitrate` +
/// `ssrcs`, sender_ssrc chỉ cần khác 0 và không trùng media SSRC.
const REMB_SENDER_SSRC: u32 = 0x4245_414E; // "BEAN"

/// Mức băng thông bean-streamer báo cho Chrome (REMB) — 2,5 Mbps là mức
/// YouTube khuyến nghị cho 1080p. Không có REMB thì Chrome mãi giữ bitrate
/// khởi đầu (~300 Kbps) và co độ phân giải xuống vài trăm pixel.
const REMB_TARGET_BITRATE_BPS: f32 = 2_500_000.0;

/// Thời gian đợi track audio (micro) về sau track video trước khi spawn ffmpeg
/// — ffmpeg phải biết sẵn input lúc khởi động, không thêm được lúc đang chạy.
const AUDIO_GRACE_WAIT: std::time::Duration = std::time::Duration::from_millis(750);

/// Trạng thái một livestream (một peer tại một thời điểm).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LiveState {
    #[default]
    Idle,
    Streaming,
    Error,
}

/// Quản lý trạng thái livestream (chia sẻ giữa task pump và tool agent).
#[derive(Clone, Default)]
pub struct LiveManager {
    inner: Arc<Mutex<LiveManagerState>>,
}

#[derive(Default)]
struct LiveManagerState {
    state: LiveState,
    last_error: Option<String>,
    /// Lỗi liên quan đến ffmpeg (đã redact, không chứa stream key/URL).
    ffmpeg_error: Option<String>,
    active: Option<LiveSession>,
    reservation: Option<u64>,
    next_id: u64,
    frames_sent: u64,
    /// Số IDR đầu vào từ Chrome. Từ phương án B (re-encode libx264), đây
    /// KHÔNG còn là keyframe đẩy lên YouTube — GOP đầu ra do ffmpeg chốt (2s);
    /// đánh giá keyframe YouTube bằng thông báo Studio, đừng dùng số này.
    keyframes_sent: u64,
}

struct LiveSession {
    id: u64,
    pc: Arc<RTCPeerConnection>,
    stop: watch::Sender<bool>,
}

impl LiveManager {
    pub fn new() -> Self {
        Self::default()
    }

    async fn reserve(&self) -> Option<u64> {
        let mut inner = self.inner.lock().await;
        if inner.reservation.is_some() {
            return None;
        }
        inner.next_id = inner.next_id.wrapping_add(1).max(1);
        let id = inner.next_id;
        inner.reservation = Some(id);
        Some(id)
    }

    async fn release_reservation(&self, id: u64) {
        let mut inner = self.inner.lock().await;
        if inner.reservation == Some(id) && inner.active.is_none() {
            inner.reservation = None;
        }
    }

    async fn install_session(
        &self,
        id: u64,
        pc: Arc<RTCPeerConnection>,
        stop: watch::Sender<bool>,
    ) -> bool {
        let mut inner = self.inner.lock().await;
        if inner.reservation != Some(id) || inner.active.is_some() {
            return false;
        }
        inner.active = Some(LiveSession { id, pc, stop });
        true
    }

    pub async fn stop(&self) {
        let session = {
            let mut inner = self.inner.lock().await;
            inner.reservation = None;
            inner.state = LiveState::Idle;
            inner.last_error = None;
            inner.active.take()
        };
        if let Some(session) = session {
            let _ = session.stop.send(true);
            let _ = session.pc.close().await;
        }
    }

    async fn peer_ended(&self, id: u64) {
        let session = {
            let mut inner = self.inner.lock().await;
            if inner
                .active
                .as_ref()
                .is_some_and(|session| session.id == id)
            {
                let session = inner.active.take();
                inner.reservation = None;
                inner.state = LiveState::Idle;
                session
            } else {
                None
            }
        };
        if let Some(session) = session {
            let _ = session.stop.send(true);
        }
    }

    async fn fail_session(&self, id: u64, message: String) {
        let session = {
            let mut inner = self.inner.lock().await;
            if inner
                .active
                .as_ref()
                .is_some_and(|session| session.id == id)
            {
                let session = inner.active.take();
                inner.reservation = None;
                inner.last_error = Some(message.clone());
                inner.ffmpeg_error = Some(message);
                inner.state = LiveState::Error;
                session
            } else {
                None
            }
        };
        if let Some(session) = session {
            let _ = session.stop.send(true);
            let _ = session.pc.close().await;
        }
    }

    /// Ghi nhận số frame/keyframe đã đẩy vào ffmpeg (dùng cho chẩn đoán trạng thái).
    async fn record_frames(&self, id: u64, frames: u64, keyframes: u64) {
        let mut inner = self.inner.lock().await;
        if inner
            .active
            .as_ref()
            .is_some_and(|session| session.id == id)
        {
            inner.frames_sent = frames;
            inner.keyframes_sent = keyframes;
        }
    }

    /// Ghi lỗi ffmpeg (đã redact) mà không nhất thiết chuyển trạng thái.
    async fn set_ffmpeg_error(&self, id: u64, error: Option<String>) {
        let mut inner = self.inner.lock().await;
        if inner
            .active
            .as_ref()
            .is_some_and(|session| session.id == id)
        {
            inner.ffmpeg_error = error;
        }
    }

    async fn session_is_active(&self, id: u64) -> bool {
        let inner = self.inner.lock().await;
        inner
            .active
            .as_ref()
            .is_some_and(|session| session.id == id)
    }

    async fn set_session_state(&self, id: u64, state: LiveState) {
        let mut inner = self.inner.lock().await;
        if inner
            .active
            .as_ref()
            .is_some_and(|session| session.id == id)
        {
            inner.state = state;
        }
    }

    async fn set_session_error(&self, id: u64, error: Option<String>) {
        let mut inner = self.inner.lock().await;
        if inner
            .active
            .as_ref()
            .is_some_and(|session| session.id == id)
        {
            inner.last_error = error;
        }
    }

    pub async fn state(&self) -> LiveState {
        self.inner.lock().await.state
    }

    pub async fn last_error(&self) -> Option<String> {
        self.inner.lock().await.last_error.clone()
    }

    pub async fn frames_sent(&self) -> u64 {
        self.inner.lock().await.frames_sent
    }

    pub async fn keyframes_sent(&self) -> u64 {
        self.inner.lock().await.keyframes_sent
    }

    pub async fn ffmpeg_error(&self) -> Option<String> {
        self.inner.lock().await.ffmpeg_error.clone()
    }
}

/// Cấu hình một phiên ingest.
///
/// * `rtmp_url`: URL RTMPS đích (kèm stream key, đọc từ env `BEAN_LIVE_TIKTOK_RTMP_URL`).
/// * `push_timeout`: trần chờ **gói video đầu tiên** sau khi ffmpeg được spawned —
///   quá hạn coi phiên lỗi (peer kết nối được nhưng không gửi frame nào thường
///   là trình duyệt treo/bị chặn capture). Sau khi frame đầu tới thì hết trần:
///   chia sẻ màn hình tĩnh hợp lệ có thể nghỉ gửi RTP hàng chục giây.
pub struct LiveConfig {
    pub rtmp_url: String,
    pub push_timeout: std::time::Duration,
}

/// Kiểm tra một khung Annex-B có chứa NAL IDR (loại 5, khung hình khấu) hay không.
/// Dùng để đếm keyframe gửi lên nền tảng livestream.
fn has_idr(annexb: &[u8]) -> bool {
    let mut i = 0;
    while i + 4 <= annexb.len() {
        if annexb[i..i + 4] != [0, 0, 0, 1] {
            i += 1;
            continue;
        }
        if i + 5 <= annexb.len() && annexb[i + 4] & 0x1f == 5 {
            return true;
        }
        i += 4;
    }
    false
}

/// Ghi SDP RTP thuần mô tả luồng Opus mà ffmpeg đọc qua UDP loopback (M36.2:
/// âm thanh micro — ffmpeg tự decode Opus, bean-streamer chỉ chuyển tiếp gói
/// RTP nguyên trạng từ trình duyệt).
fn write_audio_sdp(path: &Path, port: u16, payload_type: u8) -> std::io::Result<()> {
    let sdp = format!(
        "v=0\r\n\
         o=- 0 0 IN IP4 127.0.0.1\r\n\
         s=bean-live-audio\r\n\
         c=IN IP4 127.0.0.1\r\n\
         t=0 0\r\n\
         m=audio {port} RTP/AVP {payload_type}\r\n\
         a=rtpmap:{payload_type} opus/48000/2\r\n"
    );
    std::fs::write(path, sdp)
}

/// Trần kích thước stderr ffmpeg giữ lại để chẩn đoán (lỗi nằm ở cuối, giữ tail).
const STDERR_TAIL_LIMIT: usize = 4096;

/// Thời gian tối đa chờ task drain stderr sau khi ffmpeg thoát (EOF thường ngay).
const STDERR_DRAIN_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Ghép thông điệp lỗi của pump với stderr ffmpeg (nếu có) thành một chuỗi.
fn compose_ffmpeg_error(detail: &str, stderr: &str) -> String {
    if stderr.is_empty() {
        detail.to_owned()
    } else {
        format!("{detail} — stderr: {stderr}")
    }
}

/// Thêm một dòng stderr (đã redact) vào bộ đệm tail, cắt từ đầu nếu vượt trần
/// (cắt đúng ranh giới UTF-8, không panic với tiếng Việt/emoji).
async fn append_stderr_tail(buf: &Mutex<String>, line: &str) {
    let mut tail = buf.lock().await;
    if !tail.is_empty() {
        tail.push('\n');
    }
    tail.push_str(line);
    let excess = tail.len().saturating_sub(STDERR_TAIL_LIMIT);
    if excess > 0 {
        let mut cut = excess;
        while !tail.is_char_boundary(cut) {
            cut += 1;
        }
        tail.drain(..cut);
        tail.insert(0, '…');
    }
}

/// Đợi task drain stderr kết thúc (ffmpeg đã thoát thì EOF gần như ngay) rồi
/// trả stderr đã redact. Timeout phòng hờ drain treo.
async fn collect_stderr(task: &mut tokio::task::JoinHandle<()>, buf: &Mutex<String>) -> String {
    let _ = tokio::time::timeout(STDERR_DRAIN_WAIT, &mut *task).await;
    buf.lock().await.trim().to_owned()
}

/// Redact URL RTMPS (có thể chứa stream key) khỏi văn bản lỗi ffmpeg trước
/// khi lưu vào trạng thái, để không rò rỉ key qua API/UI.
fn redact_rtmp_url(text: &str, rtmp_url: &str) -> String {
    if rtmp_url.is_empty() {
        return text.to_owned();
    }
    text.replace(rtmp_url, "RTMP_URL_REDACTED").replace(
        &rtmp_url[rtmp_url.rfind('/').map(|i| i + 1).unwrap_or(0)..],
        "KEY_REDACTED",
    )
}

/// Chạy ffmpeg push Annex B H.264 (từ stdin) + âm thanh lên RTMPS. YouTube
/// bắt buộc phải có audio track:
/// * `Some(sdp)` — micro trình duyệt (Opus RTP qua UDP loopback, đọc theo SDP).
/// * `None` — `anullsrc` silence stereo 44.1kHz.
///
/// Kết quả spawn ffmpeg: stdin/child cho caller + handle task drain stderr
/// (stderr chỉ do pump đọc, tránh đua khi ghi thông điệp lỗi vào trạng thái).
struct FfmpegPush {
    stdin: tokio::process::ChildStdin,
    child: tokio::process::Child,
    stderr_task: tokio::task::JoinHandle<()>,
    stderr_tail: Arc<Mutex<String>>,
}

async fn spawn_ffmpeg(rtmp_url: &str, audio_sdp: Option<&Path>) -> anyhow::Result<FfmpegPush> {
    let mut child = Command::new("ffmpeg")
        .arg("-y")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        // Annex B qua stdin không mang timestamp; nếu không gán wallclock thì
        // demuxer h264 gán CFR (mặc định 25fps) → camera/WebRTC VFR phát lệch
        // tốc độ: giật lag và delay tích tụ dần.
        .arg("-use_wallclock_as_timestamps")
        .arg("1")
        .arg("-f")
        .arg("h264")
        .arg("-i")
        .arg("-") // đọc Annex B H.264 từ stdin (video)
        .args(match audio_sdp {
            // Micro (M36.2): ffmpeg nhận Opus RTP qua UDP loopback theo SDP.
            // `-use_wallclock_as_timestamps` cho input audio để cùng trục thời
            // gian wallclock với video, không lệch A/V.
            Some(sdp) => vec![
                "-use_wallclock_as_timestamps".to_owned(),
                "1".to_owned(),
                "-protocol_whitelist".to_owned(),
                "file,udp,rtp".to_owned(),
                "-i".to_owned(),
                sdp.display().to_string(),
            ],
            // Không có micro: âm thanh im lặng (YouTube bắt buộc audio track).
            None => vec![
                "-f".to_owned(),
                "lavfi".to_owned(),
                "-i".to_owned(),
                "anullsrc=channel_layout=stereo:sample_rate=44100".to_owned(),
            ],
        })
        .arg("-map")
        .arg("0:v:0") // video từ input 0 (stdin)
        .arg("-map")
        .arg("1:a:0") // âm thanh từ input 1 (audio RTP hoặc anullsrc)
        // Re-encode video (phương án B): Chrome bỏ qua PLI nên keyframe đầu vào
        // thưa (~1/40s, gây cảnh báo keyframe 44s trên YouTube). libx264 tự chốt
        // GOP đầu ra 2s (60 frame @30fps) — YouTube yêu cầu keyframe ≤ 4s.
        .arg("-c:v")
        .arg("libx264")
        .arg("-preset")
        .arg("veryfast")
        .arg("-g")
        .arg("60")
        .arg("-r")
        .arg("30") // Chrome capture vượt 30fps dù constraint; ép CFR 30
        .arg("-b:v")
        .arg("2500k")
        .arg("-maxrate")
        .arg("2500k")
        .arg("-bufsize")
        .arg("5000k")
        .arg("-pix_fmt")
        .arg("yuv420p") // một số nguồn capture là yuv444/rgb — YouTube cần 420
        .arg("-c:a")
        .arg("aac") // encode âm thanh AAC (YouTube yêu cầu)
        .arg("-b:a")
        .arg("128k")
        .arg("-f")
        .arg("flv")
        .arg(rtmp_url)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("không spawn được ffmpeg — cần cài ffmpeg trên máy host")?;

    let stdin = child.stdin.take().context("ffmpeg không có stdin")?;
    let rtmp_for_redact = rtmp_url.to_owned();
    // Drain stderr nhưng tuyệt đối không log/redact: ffmpeg có thể in URL RTMPS
    // kèm stream key khi gặp lỗi. Gom vào bộ đệm tail (trần 4KB) và log từng
    // dòng đã redact vào journal; pump là nơi duy nhất ghi lỗi vào trạng thái
    // (đua cũ làm mất stderr thật — chỉ còn "thoát sớm (mã ...)" dùng đoán mò).
    let stderr_tail = Arc::new(Mutex::new(String::new()));
    let mut stderr = child.stderr.take().context("ffmpeg không có stderr")?;
    let stderr_task = {
        let stderr_tail = Arc::clone(&stderr_tail);
        tokio::spawn(async move {
            let mut buffer = [0_u8; 1024];
            let mut pending = String::new();
            loop {
                match stderr.read(&mut buffer).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        pending.push_str(&redact_rtmp_url(
                            &String::from_utf8_lossy(&buffer[..n]),
                            &rtmp_for_redact,
                        ));
                        while let Some(pos) = pending.find('\n') {
                            let line: String = pending.drain(..=pos).collect();
                            let line = line.trim();
                            if !line.is_empty() {
                                warn!("livestream ffmpeg stderr: {line}");
                                append_stderr_tail(&stderr_tail, line).await;
                            }
                        }
                    }
                }
            }
            let rest = pending.trim();
            if !rest.is_empty() {
                warn!("livestream ffmpeg stderr: {rest}");
                append_stderr_tail(&stderr_tail, rest).await;
            }
        })
    };
    Ok(FfmpegPush {
        stdin,
        child,
        stderr_task,
        stderr_tail,
    })
}

/// Negotiate WebRTC offer từ browser (sendonly), trả answer + spawn ffmpeg +
/// task đọc track + depacketize ghi vào ffmpeg stdin.
pub async fn handle_offer(
    offer_sdp: &str,
    manager: &LiveManager,
    cfg: &LiveConfig,
) -> anyhow::Result<String> {
    let reservation = manager
        .reserve()
        .await
        .ok_or_else(|| anyhow::anyhow!("đã có livestream khác đang hoạt động"))?;
    let result = handle_reserved_offer(offer_sdp, manager, cfg, reservation).await;
    if result.is_err() {
        manager.release_reservation(reservation).await;
    }
    result
}

async fn handle_reserved_offer(
    offer_sdp: &str,
    manager: &LiveManager,
    cfg: &LiveConfig,
    reservation: u64,
) -> anyhow::Result<String> {
    crate::ensure_crypto_provider();

    let mut media_engine = MediaEngine::default();
    media_engine
        .register_default_codecs()
        .context("register default codecs")?;

    let mut settings = SettingEngine::default();
    settings.set_ice_multicast_dns_mode(webrtc::ice::mdns::MulticastDnsMode::Disabled);

    let api = APIBuilder::new()
        .with_setting_engine(settings)
        .with_media_engine(media_engine)
        .build();
    let pc = Arc::new(
        api.new_peer_connection(RTCConfiguration::default())
            .await
            .context("tạo peer connection")?,
    );

    let offer = RTCSessionDescription::offer(offer_sdp.to_owned()).context("parse SDP offer")?;
    pc.set_remote_description(offer)
        .await
        .context("apply SDP offer")?;
    let answer = pc.create_answer(None).await.context("create answer")?;
    let mut gather_complete = pc.gathering_complete_promise().await;
    pc.set_local_description(answer)
        .await
        .context("apply local answer")?;
    let _ = gather_complete.recv().await;
    let local = pc
        .local_description()
        .await
        .ok_or_else(|| anyhow::anyhow!("local description missing after set"))?;

    let (closed_tx, closed_rx) = watch::channel(false);
    if !manager
        .install_session(reservation, Arc::clone(&pc), closed_tx.clone())
        .await
    {
        let _ = pc.close().await;
        anyhow::bail!("livestream đã bị dừng trước khi hoàn tất kết nối");
    }
    manager.set_session_error(reservation, None).await;
    // State machine peer connection.
    let closed_tx_state = closed_tx.clone();
    let manager_state = manager.clone();
    pc.on_peer_connection_state_change(Box::new(move |state: RTCPeerConnectionState| {
        let mgr = manager_state.clone();
        let tx = closed_tx_state.clone();
        Box::pin(async move {
            info!("livestream peer state: {state:?}");
            if matches!(
                state,
                RTCPeerConnectionState::Closed
                    | RTCPeerConnectionState::Failed
                    | RTCPeerConnectionState::Disconnected
            ) {
                let _ = tx.send(true);
                mgr.peer_ended(reservation).await;
            }
        })
    }));

    // ffmpeg + pump task: đọc H.264 từ track, ghi Annex B vào ffmpeg stdin.
    let push_timeout = cfg.push_timeout;
    let stop_rx = closed_rx;
    // Âm thanh micro (M36.2): track audio (Opus) từ trình duyệt được chuyển tiếp
    // RTP nguyên trạng qua UDP loopback cho ffmpeg. Handler video đợi ngắn
    // AUDIO_GRACE_WAIT để biết có audio trước khi spawn ffmpeg.
    let (audio_ready_tx, audio_ready_rx) = watch::channel(false);
    let audio_sdp_path: PathBuf =
        std::env::temp_dir().join(format!("bean-live-audio-{reservation}.sdp"));
    let audio_claimed = Arc::new(AtomicBool::new(false));
    // Clone riêng cho callback on_track — không được move `pc` vào closure vì
    // `pc.on_track(...)` đang borrow nó.
    let pc_for_remb = Arc::clone(&pc);
    // `on_track` nhận TrackRemote từ browser khi browser gửi track.
    let mgr_on_track = manager.clone();
    let rtmp_on_track = cfg.rtmp_url.clone();
    let track_claimed = Arc::new(AtomicBool::new(false));
    pc.on_track(Box::new(
        move |remote: Arc<webrtc::track::track_remote::TrackRemote>, _receiver, _transceiver| {
            let mgr = mgr_on_track.clone();
            let rtmp = rtmp_on_track.clone();
            let mut stop_rx = stop_rx.clone();
            let remb_pc = Arc::clone(&pc_for_remb);
            let claimed = Arc::clone(&track_claimed);
            let audio_ready_tx = audio_ready_tx.clone();
            let audio_sdp_path = audio_sdp_path.clone();
            let audio_claimed = Arc::clone(&audio_claimed);
            // Clone trong closure (không phải ngoài) vì on_track là FnMut —
            // mỗi track đến phải còn nguyên bản gốc để lần sau dùng tiếp.
            let audio_ready_rx = audio_ready_rx.clone();
            Box::pin(async move {
                info!(
                    "livestream on_track: kind={:?} ssrc={}",
                    remote.kind(),
                    remote.ssrc()
                );
                if remote.kind() == RTPCodecType::Audio {
                    // Micro (M36.2): bind UDP loopback, ghi SDP, chuyển tiếp gói
                    // RTP Opus nguyên trạng — ffmpeg tự decode. Một track thôi.
                    if audio_claimed
                        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                        .is_err()
                    {
                        return;
                    }
                    let payload_type = remote.payload_type();
                    let ssrc = remote.ssrc();
                    let sdp_path = audio_sdp_path;
                    let mut fwd_stop = stop_rx.clone();
                    tokio::spawn(async move {
                        // Socket nguồn của forwarder (port riêng, không liên quan SDP).
                        let socket = match UdpSocket::bind("127.0.0.1:0").await {
                            Ok(socket) => socket,
                            Err(e) => {
                                warn!("livestream không mở được UDP cho audio: {e}");
                                return;
                            }
                        };
                        // Port ffmpeg nghe phải TRỐNG lúc ffmpeg bind: dò bằng socket
                        // tạm rồi nhả ngay trước khi ghi SDP. Bug cũ ghi port của
                        // chính socket forwarder vào SDP → ffmpeg luôn bind fail
                        // EADDRINUSE → AVERROR_INVALIDDATA → exit 183 (chỉ nổ khi
                        // bật micro; nhánh anullsrc không đụng tới).
                        let port = match UdpSocket::bind("127.0.0.1:0").await {
                            Ok(probe) => match probe.local_addr() {
                                Ok(addr) => addr.port(),
                                Err(e) => {
                                    warn!("livestream không lấy được cổng UDP audio: {e}");
                                    return;
                                }
                            },
                            Err(e) => {
                                warn!("livestream không dò được cổng UDP cho ffmpeg: {e}");
                                return;
                            }
                        };
                        // probe đã được nhả khi ra khỏi match — port trống cho ffmpeg.
                        if let Err(e) = write_audio_sdp(&sdp_path, port, payload_type) {
                            warn!("livestream không ghi được SDP audio: {e}");
                            return;
                        }
                        info!(
                            "livestream audio: opus pt={payload_type} ssrc={ssrc} ffmpeg_udp=127.0.0.1:{port}"
                        );
                        // Báo handler video: có audio — ffmpeg mở input từ SDP.
                        let _ = audio_ready_tx.send(true);
                        loop {
                            tokio::select! {
                                _ = fwd_stop.changed() => {
                                    if *fwd_stop.borrow() {
                                        break;
                                    }
                                }
                                packet = remote.read_rtp() => match packet {
                                    Ok((packet, _attrs)) => {
                                        if *fwd_stop.borrow() {
                                            break;
                                        }
                                        let mut buf = vec![0_u8; packet.header.marshal_size()];
                                        if packet.header.marshal_to(&mut buf).is_err() {
                                            continue;
                                        }
                                        buf.extend_from_slice(&packet.payload);
                                        let _ = socket
                                            .send_to(
                                                &buf,
                                                std::net::SocketAddr::from(([127, 0, 0, 1], port)),
                                            )
                                            .await;
                                    }
                                    Err(_) => break,
                                },
                            }
                        }
                    });
                    return;
                }
                if remote.kind() != RTPCodecType::Video {
                    warn!(
                        "livestream track không phải video (kind={:?}), bỏ qua",
                        remote.kind()
                    );
                    return;
                }

                if claimed
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
                {
                    warn!("livestream bỏ qua video track trùng");
                    return;
                }
                if !mgr.session_is_active(reservation).await {
                    return;
                }

                // REMB: answer đã negotiate `goog-remb` nên Chrome ở chế độ
                // receiver-estimated bitrate — không nhận REMB thì Chrome mãi giữ
                // bitrate khởi đầu (~300 Kbps) và co độ phân giải. Gửi ngay + định
                // kỳ 1 giây để Chrome dám encode tới 2,5 Mbps.
                // PLI 2 giây/lần: YouTube yêu cầu keyframe cách nhau tối đa 4 giây.

                // Đo thực tế (2026-12-25): Chrome BỎ QUA PLI — vẫn chỉ 1 IDR/~40s
                // với screen share tĩnh; giữ lại vì vô hại với camera, nhưng GOP
                // đầu ra lên YouTube được đảm bảo bằng re-encode ffmpeg (phương án B).
                let remb_ssrc = remote.ssrc();
                let mut remb_stop = stop_rx.clone();
                tokio::spawn(async move {
                    let mut ticker = tokio::time::interval(std::time::Duration::from_millis(1000));
                    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    let mut tick_no: u64 = 0;
                    loop {
                        tokio::select! {
                            _ = remb_stop.changed() => {
                                if *remb_stop.borrow() {
                                    break;
                                }
                            }
                            _ = ticker.tick() => {
                                tick_no += 1;
                                let remb = ReceiverEstimatedMaximumBitrate {
                                    sender_ssrc: REMB_SENDER_SSRC,
                                    bitrate: REMB_TARGET_BITRATE_BPS,
                                    ssrcs: vec![remb_ssrc],
                                };
                                let _ = remb_pc.write_rtcp(&[Box::new(remb)]).await;
                                if tick_no.is_multiple_of(2) {
                                    let pli = PictureLossIndication {
                                        sender_ssrc: REMB_SENDER_SSRC,
                                        media_ssrc: remb_ssrc,
                                    };
                                    let _ = remb_pc.write_rtcp(&[Box::new(pli)]).await;
                                }
                            }
                        }
                    }
                });

                // Spawn ffmpeg + pump. Chỉ đánh dấu Streaming sau khi frame đầu tiên
                // thực sự được ghi vào stdin ffmpeg — tránh trạng thái "streaming" ảo
                // khi trình duyệt không gửi video (YouTube sẽ hiển thị "No data").
                // Đợi ngắn track audio (micro) — ffmpeg phải biết sẵn input lúc
                // spawn. Quá hạn thì phiên này chạy video + silence.
                let audio_ready = tokio::time::timeout(AUDIO_GRACE_WAIT, async {
                    let mut rx = audio_ready_rx.clone();
                    loop {
                        if *rx.borrow_and_update() {
                            break true;
                        }
                        if rx.changed().await.is_err() {
                            break false;
                        }
                    }
                })
                .await
                .unwrap_or(false);
                let audio_sdp = if audio_ready { Some(audio_sdp_path) } else { None };
                match spawn_ffmpeg(&rtmp, audio_sdp.as_deref()).await {
                    Ok(FfmpegPush {
                        mut stdin,
                        mut child,
                        mut stderr_task,
                        stderr_tail,
                    }) => {
                        let pump_mgr = mgr.clone();
                        tokio::spawn(async move {
                            let mut depacketizer = H264Depacketizer::new();
                            let mut pump_error = None;
                            let mut frames_sent: u64 = 0;
                            let mut keyframes_sent: u64 = 0;
                            // Trần chờ frame đầu (mục doc `LiveConfig`): chỉ áp dụng tới
                            // khi gói RTP video đầu tiên về, sau đó tắt nhánh sleep.
                            let first_frame_deadline =
                                tokio::time::Instant::now() + push_timeout;
                            let mut first_frame_seen = false;
                            loop {
                                tokio::select! {
                                    changed = stop_rx.changed() => {
                                        if changed.is_err() || *stop_rx.borrow() {
                                            break;
                                        }
                                    }
                                    process = child.wait() => {
                                        // Ghép stderr thật (đã redact) — mã thoát một mình
                                        // không đủ chẩn đoán (183 = EBADFD, vô nghĩa nếu
                                        // không có dòng lỗi ffmpeg đi kèm).
                                        let detail = match process {
                                            Ok(status) => format!("ffmpeg đã thoát sớm (mã {:?})", status.code()),
                                            Err(e) => format!("không theo dõi được tiến trình ffmpeg: {e}"),
                                        };
                                        let stderr = collect_stderr(&mut stderr_task, &stderr_tail).await;
                                        pump_error = Some(compose_ffmpeg_error(&detail, &stderr));
                                        break;
                                    }
                                    _ = tokio::time::sleep_until(first_frame_deadline), if !first_frame_seen => {
                                        // ffmpeg còn sống, không đợi task drain — đọc phần
                                        // stderr đã về tới lúc này để chẩn đoán thêm.
                                        let stderr = stderr_tail.lock().await.trim().to_owned();
                                        pump_error = Some(compose_ffmpeg_error(
                                            &format!(
                                                "không nhận được video từ trình duyệt trong {push_timeout:?} — kiểm tra nguồn capture"
                                            ),
                                            &stderr,
                                        ));
                                        break;
                                    }
                                    packet = remote.read_rtp() => match packet {
                                        Ok((packet, _attrs)) => {
                                            // Nếu peer đã bị ngắt (stop đã gửi), thoát sạch,
                                            // không coi như lỗi media track.
                                            if *stop_rx.borrow() {
                                                break;
                                            }
                                            let rtp = RtpHeader {
                                                marker: packet.header.marker,
                                                payload_type: packet.header.payload_type,
                                                sequence_number: packet.header.sequence_number,
                                                timestamp: packet.header.timestamp,
                                                ssrc: packet.header.ssrc,
                                                payload: &packet.payload,
                                            };
                                            match depacketizer.push(&rtp) {
                                                Ok(nals) => {
                                                    for (_timestamp, annexb) in nals {
                                                        let is_key = has_idr(&annexb);
                                                        if stdin.write_all(&annexb).await.is_err() {
                                                            pump_error = Some("ffmpeg không nhận được dữ liệu video".to_owned());
                                                            break;
                                                        }
                                                        frames_sent += 1;
                                                        if is_key {
                                                            keyframes_sent += 1;
                                                        }
                                                    }
                                                    if pump_error.is_some() {
                                                        break;
                                                    }
                                                    if stdin.flush().await.is_err() {
                                                        pump_error = Some("không ghi được video vào ffmpeg".to_owned());
                                                        break;
                                                    }
                                                    if !first_frame_seen && frames_sent > 0 {
                                                        first_frame_seen = true;
                                                        pump_mgr
                                                            .set_session_state(reservation, LiveState::Streaming)
                                                            .await;
                                                    }
                                                    pump_mgr
                                                        .record_frames(reservation, frames_sent, keyframes_sent)
                                                        .await;
                                                }
                                                Err(e) => {
                                                    // Gói bị hỏng, bỏ qua và tiếp tục gói kế tiếp.
                                                    warn!("livestream depacketize lỗi: {e}, bỏ gói");
                                                }
                                            }
                                        }
                                        Err(error) => {
                                            warn!("livestream read_rtp failed: {error}");
                                            if *stop_rx.borrow() {
                                                break;
                                            }
                                            pump_error = Some("không đọc được media track".to_owned());
                                            break;
                                        }
                                    }
                                }
                            }
                            let _ = stdin.shutdown().await;
                            let _ = child.kill().await;
                            let _ = child.wait().await;
                            // SDP audio chỉ dùng cho phiên này — dọn ngay.
                            if let Some(path) = &audio_sdp {
                                let _ = std::fs::remove_file(path);
                            }
                            pump_mgr
                                .record_frames(reservation, frames_sent, keyframes_sent)
                                .await;
                            if let Some(message) = pump_error {
                                pump_mgr
                                    .set_ffmpeg_error(reservation, Some(message.clone()))
                                    .await;
                                pump_mgr.fail_session(reservation, message).await;
                            } else {
                                pump_mgr.peer_ended(reservation).await;
                            }
                        });
                    }
                    Err(e) => {
                        error!("livestream spawn ffmpeg thất bại: {e}");
                        let reason = format!("ffmpeg không khởi động được: {e}");
                        mgr.set_ffmpeg_error(reservation, Some(reason.clone())).await;
                        mgr.fail_session(reservation, reason).await;
                    }
                }
            })
        },
    ));

    Ok(local.sdp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_idr_detects_idr_nal() {
        // Annex-B: SPS + PPS + IDR (nal_type 5).
        let frame = [
            0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1e, // SPS
            0, 0, 0, 1, 0x68, 0xeb, // PPS
            0, 0, 0, 1, 0x65, 0x11, // IDR
        ];
        assert!(has_idr(&frame));
    }

    #[test]
    fn has_idr_non_idr_frame() {
        // Chỉ SPS + PPS, không có IDR.
        let frame = [0, 0, 0, 1, 0x67, 0x42, 0, 0, 0, 0, 1, 0x68, 0xeb];
        assert!(!has_idr(&frame));
    }

    #[test]
    fn has_idr_trailing_garbage_ignored() {
        // IDR ở giữa dữ liệu khác.
        let frame = [
            0, 0, 0, 1, 0x41, 0x01, // slice non-IDR
            0, 0, 0, 1, 0x65, 0x11, // IDR
            0, 0, 0, 1, 0x41, 0x02,
        ];
        assert!(has_idr(&frame));
    }

    #[tokio::test]
    async fn stale_reservation_release_does_not_release_new_session() {
        let manager = LiveManager::new();
        let first = manager.reserve().await;
        assert!(first.is_some());
        let Some(first) = first else {
            return;
        };

        manager.release_reservation(first).await;
        let second = manager.reserve().await;
        assert!(second.is_some());
        let Some(second) = second else {
            return;
        };

        manager.release_reservation(first).await;
        assert_eq!(manager.reserve().await, None);
        manager.release_reservation(second).await;
        assert!(manager.reserve().await.is_some());
    }
}
