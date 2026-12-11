//! Camera -> WebRTC media pump: drains RTSP-interleaved RTP, depacketizes H.264
//! to Annex-B frames (video) and forwards audio packets to their track, until
//! either side ends. Video failures end the session; audio failures never do.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use log::{info, warn};
use webrtc::media::Sample;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;

use crate::audio::{AudioIngest, pcma_duration_ns};
use crate::h264::H264Depacketizer;
use crate::rtp_h264::parse_rtp;
use crate::rtsp_client::{RtspMessage, RtspStream};

const FALLBACK_FRAME_DURATION: Duration = Duration::from_millis(33);
const RTP_CLOCK_RATE_HZ: u64 = 90_000;

fn frame_duration(previous: Option<u32>, current: u32) -> Duration {
    match previous {
        Some(previous) if current > previous => {
            let delta = u64::from(current - previous);
            Duration::from_nanos(delta * 1_000_000_000 / RTP_CLOCK_RATE_HZ)
        }
        _ => FALLBACK_FRAME_DURATION,
    }
}

/// Audio side of the pump: turns interleaved audio RTP packets into samples on
/// the WebRTC audio track. Best-effort by design — every failure is logged and
/// the packet dropped so the video path keeps running.
pub struct AudioPump {
    track: Arc<TrackLocalStaticSample>,
    ingest: AudioIngest,
    expected_pt: u8,
    clock_rate: u32,
    opus: bool,
    last_timestamp: Option<u32>,
}

impl AudioPump {
    pub fn new(
        track: Arc<TrackLocalStaticSample>,
        ingest: AudioIngest,
        expected_pt: u8,
        clock_rate: u32,
        opus: bool,
    ) -> Self {
        Self {
            track,
            ingest,
            expected_pt,
            clock_rate,
            opus,
            last_timestamp: None,
        }
    }

    /// Consumes one interleaved audio RTP packet end to end (parse → ingest →
    /// write to the browser track). Never fatal: every failure is logged here
    /// and the packet dropped.
    pub async fn push(&mut self, packet: &[u8]) {
        let rtp = match parse_rtp(packet) {
            Ok(rtp) => rtp,
            Err(message) => {
                warn!("audio: bad RTP packet: {message}");
                return;
            }
        };
        if rtp.payload_type != self.expected_pt {
            return; // telephone-event or a payload we did not negotiate: ignore
        }
        let payload = match self.ingest.ingest(rtp.payload) {
            Ok(payload) => payload,
            Err(message) => {
                warn!("audio ingest: {message}");
                return;
            }
        };
        let duration = self.sample_duration(rtp.timestamp, payload.len());
        self.last_timestamp = Some(rtp.timestamp);
        let sample = Sample {
            data: Bytes::from(payload),
            duration,
            ..Default::default()
        };
        if let Err(e) = self.track.write_sample(&sample).await {
            warn!("audio write sample: {e}");
        }
    }

    fn sample_duration(&self, timestamp: u32, payload_len: usize) -> Duration {
        if matches!(self.ingest, AudioIngest::AacToPcma(_)) {
            // Transcoded output is always PCMA at 8 kHz: one byte per sample.
            return Duration::from_nanos(pcma_duration_ns(payload_len));
        }
        match self.last_timestamp {
            Some(previous) if timestamp > previous => {
                let delta = u64::from(timestamp - previous);
                Duration::from_nanos(delta * 1_000_000_000 / u64::from(self.clock_rate))
            }
            _ if self.opus => Duration::from_millis(20),
            _ => Duration::from_nanos(
                payload_len as u64 * 1_000_000_000 / u64::from(self.clock_rate),
            ),
        }
    }
}

/// Drives one connected RTSP session into the browser tracks. Cleans up on
/// exit: sends TEARDOWN to the camera and closes the peer connection.
pub async fn pump(
    mut stream: RtspStream,
    track: Arc<TrackLocalStaticSample>,
    mut audio: Option<AudioPump>,
    pc: Arc<RTCPeerConnection>,
    mut closed: tokio::sync::watch::Receiver<bool>,
) {
    let mut depacketizer = H264Depacketizer::new();
    let mut last_frame_timestamp: Option<u32> = None;
    let mut keepalive = tokio::time::interval(stream.keepalive_interval);
    keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    keepalive.tick().await; // the first interval tick fires immediately; skip it

    let stop_reason: String = loop {
        // All select arms are cancel-safe; raw socket reads live in the dedicated
        // reader task (see RtspClient::into_play_stream) and are never dropped mid-frame.
        tokio::select! {
            _ = keepalive.tick() => {
                if let Err(e) = stream.writer.send_keepalive().await {
                    break format!("camera keepalive failed: {e}");
                }
            }
            _ = closed.changed() => break "browser session ended".to_owned(),
            message = stream.messages.recv() => match message {
                Some(Ok(RtspMessage::Response(_))) => {}
                Some(Ok(RtspMessage::VideoRtp(packet))) => {
                    if let Err(e) =
                        ingest_packet(&mut depacketizer, &mut last_frame_timestamp, &track, &packet)
                            .await
                    {
                        break e;
                    }
                }
                Some(Ok(RtspMessage::AudioRtp(packet))) => {
                    // Audio failures must never break the stream; AudioPump logs
                    // and drops instead. Without a pump the packets are dropped.
                    if let Some(audio) = audio.as_mut() {
                        audio.push(&packet).await;
                    }
                }
                Some(Err(e)) => break format!("camera stream error: {e}"),
                None => break "camera stream ended".to_owned(),
            },
        }
    };
    info!("media pump stopped: {stop_reason}");

    let _ = stream.writer.send_teardown().await;
    let _ = pc.close().await;
}

async fn ingest_packet(
    depacketizer: &mut H264Depacketizer,
    last_frame_timestamp: &mut Option<u32>,
    track: &TrackLocalStaticSample,
    packet: &[u8],
) -> Result<(), String> {
    let rtp = parse_rtp(packet).map_err(|m| format!("bad RTP packet: {m}"))?;
    let frames = depacketizer
        .push(&rtp)
        .map_err(|m| format!("H.264 depacketize: {m}"))?;
    for (rtp_timestamp, frame) in frames {
        let duration = frame_duration(*last_frame_timestamp, rtp_timestamp);
        *last_frame_timestamp = Some(rtp_timestamp);
        let sample = Sample {
            data: Bytes::from(frame),
            duration,
            ..Default::default()
        };
        track
            .write_sample(&sample)
            .await
            .map_err(|e| format!("write sample: {e}"))?;
    }
    Ok(())
}
