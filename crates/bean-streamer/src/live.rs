//! Live stream ingest — trình duyệt gửi video H.264 qua WebRTC `sendonly`
//! (webcam / quay màn hình), bean-streamer depacketize RFC 6184 -> Annex B
//! rồi pipe vào `ffmpeg` push RTMPS lên nền tảng xã hội (TikTok đầu tiên, D34).
//!
//! # Ranh giới v1 (M36)
//!
//! * **Video**: H.264 pass-through (không encode lại — browser đã mã hóa phần
//!   cứng), depacketize Single NAL Unit + FU-A + STAP-A, ghi Annex B vào stdin ffmpeg.
//! * **Audio**: ffmpeg thêm `anullsrc` stereo 44.1kHz encode AAC (YouTube bắt
//!   buộc phải có audio track). Không có âm thanh thật từ micro.
//! * Một stream tại một thời điểm (một peer WebRTC), trạng thái `LiveState`.
//! * `rtmp_url` + stream key truyền từ ngoài (bean-web đọc secret `secrets.env`,
//!   không bao giờ vào log/response/audit).

use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context;
use log::{error, info, warn};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::{Mutex, watch};
use webrtc::api::APIBuilder;
use webrtc::api::media_engine::MediaEngine;
use webrtc::api::setting_engine::SettingEngine;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::rtcp::payload_feedbacks::receiver_estimated_maximum_bitrate::ReceiverEstimatedMaximumBitrate;
use webrtc::rtp_transceiver::rtp_codec::RTPCodecType;

use crate::h264::H264Depacketizer;
use crate::rtp_h264::RtpHeader;

/// SSRC ảo của bean-streamer khi gửi RTCP REMB — Chrome chỉ đọc `bitrate` +
/// `ssrcs`, sender_ssrc chỉ cần khác 0 và không trùng media SSRC.
const REMB_SENDER_SSRC: u32 = 0x4245_414E; // "BEAN"

/// Mức băng thông bean-streamer báo cho Chrome (REMB) — 2,5 Mbps là mức
/// YouTube khuyến nghị cho 1080p. Không có REMB thì Chrome mãi giữ bitrate
/// khởi đầu (~300 Kbps) và co độ phân giải xuống vài trăm pixel.
const REMB_TARGET_BITRATE_BPS: f32 = 2_500_000.0;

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

/// Chạy ffmpeg push Annex B H.264 (từ stdin) + âm thanh im lặng (anullsrc)
/// lên RTMPS. YouTube bắt buộc phải có audio track, nên thêm anullsrc stereo
/// 44.1kHz encode AAC để stream bị từ chối do thiếu âm thanh.
///
/// Trả `(mut stdin, child)` — caller đụng stderr/stdout của child để không block.
async fn spawn_ffmpeg(
    rtmp_url: &str,
    manager: &LiveManager,
    reservation: u64,
) -> anyhow::Result<(tokio::process::ChildStdin, tokio::process::Child)> {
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
        .arg("-f")
        .arg("lavfi")
        .arg("-i")
        .arg("anullsrc=channel_layout=stereo:sample_rate=44100") // âm thanh im lặng
        .arg("-map")
        .arg("0:v:0") // video từ input 0 (stdin)
        .arg("-map")
        .arg("1:a:0") // âm thanh từ input 1 (anullsrc)
        .arg("-c:v")
        .arg("copy") // pass-through video, không encode lại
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
    let pump_mgr = manager.clone();
    let rtmp_for_redact = rtmp_url.to_owned();
    // Drain stderr nhưng tuyệt đối không log thẳng: ffmpeg có thể in URL RTMPS
    // kèm stream key khi gặp lỗi. Chỉ giữ thông điệp cuối cùng (đã redact) vào
    // trạng thái để người dùng/xem qua API có thể chẩn đoán.
    let mut stderr = child.stderr.take().context("ffmpeg không có stderr")?;
    tokio::spawn(async move {
        let mut buffer = [0_u8; 1024];
        let mut last_error: Option<String> = None;
        loop {
            match stderr.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let text = String::from_utf8_lossy(&buffer[..n]);
                    let redacted = redact_rtmp_url(&text, &rtmp_for_redact);
                    if !redacted.trim().is_empty() {
                        last_error = Some(redacted.trim().to_owned());
                    }
                }
            }
        }
        if let Some(msg) = last_error {
            let _ = pump_mgr.set_ffmpeg_error(reservation, Some(msg)).await;
        }
    });
    Ok((stdin, child))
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
            Box::pin(async move {
                info!(
                    "livestream on_track: kind={:?} ssrc={}",
                    remote.kind(),
                    remote.ssrc()
                );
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
                let remb_ssrc = remote.ssrc();
                let mut remb_stop = stop_rx.clone();
                tokio::spawn(async move {
                    let mut ticker = tokio::time::interval(std::time::Duration::from_millis(1000));
                    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    loop {
                        tokio::select! {
                            _ = remb_stop.changed() => {
                                if *remb_stop.borrow() {
                                    break;
                                }
                            }
                            _ = ticker.tick() => {
                                let remb = ReceiverEstimatedMaximumBitrate {
                                    sender_ssrc: REMB_SENDER_SSRC,
                                    bitrate: REMB_TARGET_BITRATE_BPS,
                                    ssrcs: vec![remb_ssrc],
                                };
                                let _ = remb_pc.write_rtcp(&[Box::new(remb)]).await;
                            }
                        }
                    }
                });

                // Spawn ffmpeg + pump. Chỉ đánh dấu Streaming sau khi frame đầu tiên
                // thực sự được ghi vào stdin ffmpeg — tránh trạng thái "streaming" ảo
                // khi trình duyệt không gửi video (YouTube sẽ hiển thị "No data").
                match spawn_ffmpeg(&rtmp, &mgr, reservation).await {
                    Ok((mut stdin, mut child)) => {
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
                                        pump_error = Some(match process {
                                            Ok(status) => format!("ffmpeg đã thoát sớm (mã {:?})", status.code()),
                                            Err(_) => "không theo dõi được tiến trình ffmpeg".to_owned(),
                                        });
                                        break;
                                    }
                                    _ = tokio::time::sleep_until(first_frame_deadline), if !first_frame_seen => {
                                        pump_error = Some(format!(
                                            "không nhận được video từ trình duyệt trong {push_timeout:?} — kiểm tra nguồn capture"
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
