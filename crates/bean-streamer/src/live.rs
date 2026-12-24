//! Live stream ingest — trình duyệt gửi video H.264 qua WebRTC `sendonly`
//! (webcam / quay màn hình), bean-streamer depacketize RFC 6184 -> Annex B
//! rồi pipe vào `ffmpeg` push RTMPS lên nền tảng xã hội (TikTok đầu tiên, D34).
//!
//! # Ranh giới v1 (M36)
//!
//! * **Video**: H.264 pass-through (không encode lại — browser đã mã hóa phần
//!   cứng), depacketize Single NAL Unit + FU-A, ghi Annex B vào stdin ffmpeg.
//! * **Audio**: chưa hỗ trợ. UI không xin quyền micro và chỉ gửi video; không
//!   được quảng bá stream có âm thanh cho đến khi pipeline Opus→AAC/FLV hoàn chỉnh.
//! * Một stream tại một thời điểm (một peer WebRTC), trạng thái `LiveState`.
//! * `rtmp_url` + stream key truyền từ ngoài (bean-web đọc secret `secrets.env`,
//!   không bao giờ vào log/response/audit).

use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context;
use bytes::Bytes;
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
use webrtc::rtp_transceiver::rtp_codec::RTPCodecType;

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
    active: Option<LiveSession>,
    reservation: Option<u64>,
    next_id: u64,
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
                inner.last_error = Some(message);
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
}

/// Cấu hình một phiên ingest.
///
/// * `rtmp_url`: URL RTMPS đích (kèm stream key, đọc từ env `BEAN_LIVE_TIKTOK_RTMP_URL`).
/// * `push_timeout`: trần chờ **gói video đầu tiên** sau khi ffmpeg được spawn —
///   quá hạn coi phiên lỗi (peer kết nối được nhưng không gửi frame nào thường
///   là trình duyệt treo/bị chặn capture). Sau khi frame đầu tới thì hết trần:
///   chia sẻ màn hình tĩnh hợp lệ có thể nghỉ gửi RTP hàng chục giây.
pub struct LiveConfig {
    pub rtmp_url: String,
    pub push_timeout: std::time::Duration,
}

/// Ghép các gói RTP H.264 liên tiếp thành NAL unit Annex B. FU-A có thể trải
/// qua nhiều packet; mất packet/sequence sẽ huỷ fragment để tránh gửi frame hỏng.
#[derive(Default)]
struct H264Depacketizer {
    fragment: Option<Vec<u8>>,
    last_sequence: Option<u16>,
}

impl H264Depacketizer {
    fn push(&mut self, payload: &[u8], sequence: u16) -> Vec<Bytes> {
        if let Some(last) = self.last_sequence
            && sequence != last.wrapping_add(1)
        {
            self.fragment = None;
        }
        self.last_sequence = Some(sequence);
        if payload.is_empty() {
            self.fragment = None;
            return Vec::new();
        }

        let mut out = Vec::new();
        match payload[0] & 0x1f {
            1..=23 => {
                let mut nal = Vec::with_capacity(payload.len() + 4);
                nal.extend_from_slice(&[0, 0, 0, 1]);
                nal.extend_from_slice(payload);
                out.push(Bytes::from(nal));
            }
            24 => {
                let mut rest = &payload[1..];
                while rest.len() >= 2 {
                    let len = usize::from(u16::from_be_bytes([rest[0], rest[1]]));
                    rest = &rest[2..];
                    if len == 0 || rest.len() < len {
                        out.clear();
                        break;
                    }
                    let mut nal = Vec::with_capacity(len + 4);
                    nal.extend_from_slice(&[0, 0, 0, 1]);
                    nal.extend_from_slice(&rest[..len]);
                    out.push(Bytes::from(nal));
                    rest = &rest[len..];
                }
                if !rest.is_empty() {
                    out.clear();
                }
            }
            28 if payload.len() >= 3 => {
                let indicator = payload[0];
                let header = payload[1];
                let start = header & 0x80 != 0;
                let end = header & 0x40 != 0;
                if start {
                    let mut fragment = Vec::with_capacity(payload.len() + 16);
                    fragment.push((indicator & 0xe0) | (header & 0x1f));
                    fragment.extend_from_slice(&payload[2..]);
                    self.fragment = Some(fragment);
                } else if let Some(fragment) = self.fragment.as_mut() {
                    fragment.extend_from_slice(&payload[2..]);
                }
                if end && let Some(fragment) = self.fragment.take() {
                    let mut nal = Vec::with_capacity(fragment.len() + 4);
                    nal.extend_from_slice(&[0, 0, 0, 1]);
                    nal.extend_from_slice(&fragment);
                    out.push(Bytes::from(nal));
                }
            }
            _ => self.fragment = None,
        }
        out
    }
}

/// Chạy ffmpeg push Annex B H.264 từ stdin lên RTMPS.
///
/// Trả `(mut stdin, child)` — caller đụng stderr/stdout của child để không block.
async fn spawn_ffmpeg(
    rtmp_url: &str,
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
        .arg("-") // đọc Annex B H.264 từ stdin
        .arg("-c:v")
        .arg("copy") // pass-through, không encode lại
        .arg("-f")
        .arg("flv")
        .arg(rtmp_url)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("không spawn được ffmpeg — cần cài ffmpeg trên máy host")?;

    let stdin = child.stdin.take().context("ffmpeg không có stdin")?;
    // Luôn drain stderr, nhưng tuyệt đối không log nội dung vì ffmpeg có thể in
    // URL RTMPS kèm stream key khi gặp lỗi.
    let mut stderr = child.stderr.take().context("ffmpeg không có stderr")?;
    tokio::spawn(async move {
        let mut buffer = [0_u8; 1024];
        loop {
            match stderr.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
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
    // `on_track` nhận TrackRemote từ browser khi browser gửi track.
    let mgr_on_track = manager.clone();
    let rtmp_on_track = cfg.rtmp_url.clone();
    let track_claimed = Arc::new(AtomicBool::new(false));
    pc.on_track(Box::new(
        move |remote: Arc<webrtc::track::track_remote::TrackRemote>, _receiver, _transceiver| {
            let mgr = mgr_on_track.clone();
            let rtmp = rtmp_on_track.clone();
            let mut stop_rx = stop_rx.clone();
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

                // Spawn ffmpeg + pump.
                match spawn_ffmpeg(&rtmp).await {
                    Ok((mut stdin, mut child)) => {
                        mgr.set_session_state(reservation, LiveState::Streaming).await;
                        let pump_mgr = mgr.clone();
                        tokio::spawn(async move {
                            let mut depacketizer = H264Depacketizer::default();
                            let mut pump_error = None;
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
                                            first_frame_seen = true;
                                            let nals = depacketizer.push(
                                                &packet.payload,
                                                packet.header.sequence_number,
                                            );
                                            for nal in nals {
                                                if stdin.write_all(&nal).await.is_err() {
                                                    pump_error = Some("ffmpeg không nhận được dữ liệu video".to_owned());
                                                    break;
                                                }
                                            }
                                            if pump_error.is_some() {
                                                break;
                                            }
                                            if stdin.flush().await.is_err() {
                                                pump_error = Some("không ghi được video vào ffmpeg".to_owned());
                                                break;
                                            }
                                        }
                                        Err(error) => {
                                            warn!("livestream read_rtp failed: {error}");
                                            pump_error = Some("không đọc được media track".to_owned());
                                            break;
                                        }
                                    }
                                }
                            }
                            let _ = stdin.shutdown().await;
                            let _ = child.kill().await;
                            let _ = child.wait().await;
                            if let Some(message) = pump_error {
                                pump_mgr.fail_session(reservation, message).await;
                            } else {
                                pump_mgr.peer_ended(reservation).await;
                            }
                        });
                    }
                    Err(e) => {
                        error!("livestream spawn ffmpeg thất bại: {e}");
                        mgr.fail_session(reservation, format!("ffmpeg không khởi động được: {e}"))
                            .await;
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
    fn depacketize_single_nal() {
        let payload = [0x67, 0x42, 0x00, 0x1e];
        let nals = H264Depacketizer::default().push(&payload, 7);
        assert_eq!(nals.len(), 1);
        assert_eq!(&nals[0][..4], &[0, 0, 0, 1]);
        assert_eq!(&nals[0][4..], &payload[..]);
    }

    #[test]
    fn depacketize_fu_a_fragments_across_packets() {
        let mut depacketizer = H264Depacketizer::default();
        assert!(depacketizer.push(&[0x7c, 0x87, 0x42, 0x00], 10).is_empty());
        let nals = depacketizer.push(&[0x7c, 0x47, 0x1e], 11);
        assert_eq!(nals.len(), 1);
        assert_eq!(&nals[0][..4], &[0, 0, 0, 1]);
        assert_eq!(&nals[0][4..], &[0x67, 0x42, 0x00, 0x1e]);
    }

    #[test]
    fn depacketize_fu_a_discards_lost_fragment() {
        let mut depacketizer = H264Depacketizer::default();
        assert!(depacketizer.push(&[0x7c, 0x87, 0x42], 1).is_empty());
        assert!(depacketizer.push(&[0x7c, 0x47, 0x00], 3).is_empty());
    }

    #[test]
    fn depacketize_empty() {
        assert!(H264Depacketizer::default().push(&[], 1).is_empty());
    }

    #[test]
    fn depacketize_stap_a() {
        let payload = [0x78, 0x00, 0x04, 0x67, 0x42, 0x00, 0x1e];
        let nals = H264Depacketizer::default().push(&payload, 1);
        assert_eq!(nals.len(), 1);
        assert_eq!(&nals[0][4..], &[0x67, 0x42, 0x00, 0x1e]);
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
