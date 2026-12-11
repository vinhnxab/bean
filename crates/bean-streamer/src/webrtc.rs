//! Browser-facing WebRTC side: one H.264 send track, one peer per process (MVP).

use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use log::{info, warn};
use tokio::sync::watch;
use webrtc::api::APIBuilder;
use webrtc::api::media_engine::MediaEngine;
use webrtc::api::setting_engine::SettingEngine;
use webrtc::ice_transport::ice_connection_state::RTCIceConnectionState;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::rtp_transceiver::rtp_codec::RTCRtpCodecCapability;
use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;

/// A negotiated answer plus everything the media pump needs to run and stop.
pub struct WebRtcAnswer {
    pub pc: Arc<RTCPeerConnection>,
    pub track: Arc<TrackLocalStaticSample>,
    pub answer_sdp: String,
    pub closed: watch::Receiver<bool>,
}

/// If ICE has not connected this long after the answer was produced, the peer
/// is never going to (ICE failed timeout is 25s; a browser tab that vanished
/// without teardown would otherwise keep its sockets and the peer slot forever).
const CONNECT_WATCHDOG: Duration = Duration::from_secs(45);

pub async fn handle_offer(offer_sdp: &str) -> anyhow::Result<WebRtcAnswer> {
    crate::ensure_crypto_provider();

    let mut media_engine = MediaEngine::default();
    media_engine
        .register_default_codecs()
        .context("register default codecs")?;

    // Single-machine MVP: the browser is always on this host, so connectivity
    // checks arriving from unknown sources (peer-reflexive) are the whole story.
    // Resolving the browser's mDNS-obfuscated candidates through our own mDNS
    // socket only added a second, unreliable path (resolved-IP vs source-IP
    // mismatches produce endless "no such remote" discards) — drop it entirely.
    let mut settings = SettingEngine::default();
    settings.set_ice_multicast_dns_mode(webrtc::ice::mdns::MulticastDnsMode::Disabled);

    let api = APIBuilder::new()
        .with_setting_engine(settings)
        .with_media_engine(media_engine)
        .build();
    let pc = Arc::new(
        api.new_peer_connection(RTCConfiguration::default())
            .await
            .context("create peer connection")?,
    );

    let track = Arc::new(TrackLocalStaticSample::new(
        RTCRtpCodecCapability {
            mime_type: "video/h264".to_owned(),
            clock_rate: 90000,
            ..Default::default()
        },
        "bean-video".to_owned(),
        "bean-stream".to_owned(),
    ));
    // The send track must exist before the remote offer is applied so the answer
    // negotiates a media section for it.
    pc.add_track(track.clone()).await.context("add track")?;

    let offer = RTCSessionDescription::offer(offer_sdp.to_owned()).context("parse SDP offer")?;
    pc.set_remote_description(offer)
        .await
        .context("apply SDP offer")?;
    let answer = pc.create_answer(None).await.context("create answer")?;

    // Non-trickle: hold the answer until ICE gathering finishes so it carries candidates.
    let mut gather_complete = pc.gathering_complete_promise().await;
    pc.set_local_description(answer)
        .await
        .context("apply local answer")?;
    let _ = gather_complete.recv().await;
    let local = pc
        .local_description()
        .await
        .ok_or_else(|| anyhow::anyhow!("local description missing after set"))?;
    for line in local.sdp.lines().filter(|l| l.starts_with("a=candidate:")) {
        info!("answer candidate: {line}");
    }

    let (closed_tx, closed_rx) = watch::channel(false);
    pc.on_peer_connection_state_change(Box::new(move |state: RTCPeerConnectionState| {
        info!("peer connection state: {state:?}");
        if matches!(
            state,
            RTCPeerConnectionState::Closed
                | RTCPeerConnectionState::Failed
                | RTCPeerConnectionState::Disconnected
        ) {
            let _ = closed_tx.send(true);
        }
        Box::pin(async {})
    }));

    let (ice_tx, mut ice_rx) = watch::channel(RTCIceConnectionState::New);
    pc.on_ice_connection_state_change(Box::new(move |state: RTCIceConnectionState| {
        info!("ICE connection state: {state:?}");
        let _ = ice_tx.send(state);
        Box::pin(async {})
    }));

    // Watchdog: free the peer slot (and the camera session) when a peer never
    // connects. Its diagnostics are the only record of why ICE stalled, since
    // without it a vanished browser tab can leave the pc alive indefinitely.
    let watchdog_pc = Arc::clone(&pc);
    tokio::spawn(async move {
        let deadline = tokio::time::sleep(CONNECT_WATCHDOG);
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                _ = &mut deadline => {
                    warn!(
                        "peer never connected within {:?} (last ICE state {:?}); closing",
                        CONNECT_WATCHDOG,
                        ice_rx.borrow().clone()
                    );
                    let _ = watchdog_pc.close().await;
                    return;
                }
                changed = ice_rx.changed() => {
                    if changed.is_err() {
                        return; // pc dropped
                    }
                    if matches!(
                        *ice_rx.borrow(),
                        RTCIceConnectionState::Connected | RTCIceConnectionState::Completed
                    ) {
                        return;
                    }
                }
            }
        }
    });

    Ok(WebRtcAnswer {
        pc,
        track,
        answer_sdp: local.sdp,
        closed: closed_rx,
    })
}
