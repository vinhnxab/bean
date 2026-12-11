//! ICE/DTLS loopback: a webrtc-rs client peer (mimicking the browser's recvonly
//! video transceiver) connects against `handle_offer`'s non-trickle answer.
//! No camera required — this isolates WebRTC from the RTSP side entirely.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use bean_streamer::webrtc::handle_offer;
use webrtc::api::APIBuilder;
use webrtc::api::media_engine::MediaEngine;
use webrtc::api::setting_engine::SettingEngine;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::rtp_transceiver::RTCRtpTransceiverInit;
use webrtc::rtp_transceiver::rtp_codec::RTPCodecType;
use webrtc::rtp_transceiver::rtp_transceiver_direction::RTCRtpTransceiverDirection;

fn candidate_lines(sdp: &str) -> Vec<&str> {
    sdp.lines()
        .filter(|l| l.starts_with("a=candidate:"))
        .collect()
}

async fn wait_connected(client: &RTCPeerConnection, context: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        match client.connection_state() {
            RTCPeerConnectionState::Connected => break,
            RTCPeerConnectionState::Failed | RTCPeerConnectionState::Closed => {
                panic!(
                    "{context}: peer connection reached {:?}",
                    client.connection_state()
                );
            }
            _ => {}
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{context}: ICE/DTLS never connected within 20s (last state {:?})",
            client.connection_state()
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    eprintln!("{context}: LOOPBACK CONNECTED");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ice_loopback_connects_without_camera() {
    bean_streamer::ensure_crypto_provider();
    // --- client side ("browser") -------------------------------------------
    let mut media_engine = MediaEngine::default();
    media_engine
        .register_default_codecs()
        .expect("client codecs");
    let api = APIBuilder::new().with_media_engine(media_engine).build();
    let client = api
        .new_peer_connection(RTCConfiguration::default())
        .await
        .expect("client pc");
    client
        .add_transceiver_from_kind(
            RTPCodecType::Video,
            Some(RTCRtpTransceiverInit {
                direction: RTCRtpTransceiverDirection::Recvonly,
                send_encodings: vec![],
            }),
        )
        .await
        .expect("client recvonly video transceiver");

    client.on_ice_connection_state_change(Box::new(|state| {
        eprintln!("client ICE state: {state:?}");
        Box::pin(async {})
    }));

    // Non-trickle offer, exactly like web/index.html does.
    let mut client_gather = client.gathering_complete_promise().await;
    let offer = client.create_offer(None).await.expect("create offer");
    client
        .set_local_description(offer)
        .await
        .expect("client set local");
    let _ = client_gather.recv().await;
    let offer_sdp = client
        .local_description()
        .await
        .expect("client local description")
        .sdp;
    assert!(
        !candidate_lines(&offer_sdp).is_empty(),
        "client offer has no candidates"
    );

    // --- server side under test ---------------------------------------------
    let answer = tokio::time::timeout(Duration::from_secs(15), handle_offer(&offer_sdp, None))
        .await
        .expect("handle_offer must return (gathering must not hang)")
        .expect("server handle_offer");

    let candidates = candidate_lines(&answer.answer_sdp);
    assert!(
        !candidates.is_empty(),
        "answer carries no ICE candidates:\n{}",
        answer.answer_sdp
    );
    // Default MulticastDnsMode is QueryOnly: local candidates must be real IPs.
    for line in &candidates {
        assert!(
            !line.contains(".local"),
            "answer leaked an mDNS hostname candidate: {line}"
        );
    }
    eprintln!("answer candidates:\n{}", candidates.join("\n"));

    answer.pc.on_ice_connection_state_change(Box::new(|state| {
        eprintln!("server ICE state: {state:?}");
        Box::pin(async {})
    }));

    client
        .set_remote_description(
            RTCSessionDescription::answer(answer.answer_sdp.clone()).expect("parse answer sdp"),
        )
        .await
        .expect("client set remote answer");

    // --- wait for ICE + DTLS -------------------------------------------------
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        match client.connection_state() {
            RTCPeerConnectionState::Connected => break,
            RTCPeerConnectionState::Failed | RTCPeerConnectionState::Closed => {
                panic!(
                    "peer connection reached {:?}; answer candidates:\n{}",
                    client.connection_state(),
                    candidates.join("\n")
                );
            }
            _ => {}
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "ICE/DTLS never connected within 20s (last state {:?}); answer candidates:\n{}",
            client.connection_state(),
            candidates.join("\n")
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    wait_connected(&client, "real-ip loopback").await;

    let _ = client.close().await;
    let _ = answer.pc.close().await;
}

/// Chrome obfuscates its host candidates as mDNS `.local` names. The server
/// disables mDNS entirely (MulticastDnsMode::Disabled) — resolving a remote
/// `.local` name via our own mDNS socket answered from a different source IP,
/// which wedged the ICE agent in an endless `discard success message` loop.
/// So the server ignores `.local` candidates and this connection only works
/// through peer-reflexive discovery, exactly like the prflx-only test below.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ice_loopback_connects_with_mdns_candidates() {
    bean_streamer::ensure_crypto_provider();
    let mut media_engine = MediaEngine::default();
    media_engine
        .register_default_codecs()
        .expect("client codecs");
    let mut settings = SettingEngine::default();
    settings.set_ice_multicast_dns_mode(webrtc::ice::mdns::MulticastDnsMode::QueryAndGather);
    let api = APIBuilder::new()
        .with_setting_engine(settings)
        .with_media_engine(media_engine)
        .build();
    let client = api
        .new_peer_connection(RTCConfiguration::default())
        .await
        .expect("client pc");
    client
        .add_transceiver_from_kind(
            RTPCodecType::Video,
            Some(RTCRtpTransceiverInit {
                direction: RTCRtpTransceiverDirection::Recvonly,
                send_encodings: vec![],
            }),
        )
        .await
        .expect("client recvonly video transceiver");

    client.on_ice_connection_state_change(Box::new(|state| {
        eprintln!("client ICE state: {state:?}");
        Box::pin(async {})
    }));

    let mut client_gather = client.gathering_complete_promise().await;
    let offer = client.create_offer(None).await.expect("create offer");
    client
        .set_local_description(offer)
        .await
        .expect("client set local");
    let _ = client_gather.recv().await;
    let offer_sdp = client
        .local_description()
        .await
        .expect("client local description")
        .sdp;
    let offer_candidates = candidate_lines(&offer_sdp);
    assert!(
        offer_candidates.iter().any(|l| l.contains(".local")),
        "expected the client to gather mDNS candidates; got:\n{}",
        offer_candidates.join("\n")
    );

    let answer = tokio::time::timeout(Duration::from_secs(15), handle_offer(&offer_sdp, None))
        .await
        .expect("handle_offer must return (gathering must not hang)")
        .expect("server handle_offer");

    client
        .set_remote_description(
            RTCSessionDescription::answer(answer.answer_sdp.clone()).expect("parse answer sdp"),
        )
        .await
        .expect("client set remote answer");

    wait_connected(&client, "mdns loopback").await;

    let _ = client.close().await;
    let _ = answer.pc.close().await;
}

/// If the server cannot resolve the browser's mDNS candidates, the only path
/// left is peer-reflexive discovery: the browser's connectivity checks arrive
/// from an address the server never saw, and the server must respond to them.
/// Simulate that by stripping every candidate line from the offer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ice_loopback_connects_without_any_remote_candidates() {
    bean_streamer::ensure_crypto_provider();
    let mut media_engine = MediaEngine::default();
    media_engine
        .register_default_codecs()
        .expect("client codecs");
    let api = APIBuilder::new().with_media_engine(media_engine).build();
    let client = api
        .new_peer_connection(RTCConfiguration::default())
        .await
        .expect("client pc");
    client
        .add_transceiver_from_kind(
            RTPCodecType::Video,
            Some(RTCRtpTransceiverInit {
                direction: RTCRtpTransceiverDirection::Recvonly,
                send_encodings: vec![],
            }),
        )
        .await
        .expect("client recvonly video transceiver");

    client.on_ice_connection_state_change(Box::new(|state| {
        eprintln!("client ICE state: {state:?}");
        Box::pin(async {})
    }));

    let mut client_gather = client.gathering_complete_promise().await;
    let offer = client.create_offer(None).await.expect("create offer");
    client
        .set_local_description(offer)
        .await
        .expect("client set local");
    let _ = client_gather.recv().await;
    let full_offer = client
        .local_description()
        .await
        .expect("client local description")
        .sdp;
    let stripped_offer: String = full_offer
        .lines()
        .filter(|l| !l.starts_with("a=candidate:") && *l != "a=end-of-candidates")
        .map(|l| format!("{l}\n"))
        .collect();
    assert!(candidate_lines(&stripped_offer).is_empty());

    let answer = tokio::time::timeout(Duration::from_secs(15), handle_offer(&stripped_offer, None))
        .await
        .expect("handle_offer must return (gathering must not hang)")
        .expect("server handle_offer");
    assert!(!candidate_lines(&answer.answer_sdp).is_empty());

    client
        .set_remote_description(
            RTCSessionDescription::answer(answer.answer_sdp.clone()).expect("parse answer sdp"),
        )
        .await
        .expect("client set remote answer");

    wait_connected(&client, "prflx-only loopback").await;

    let _ = client.close().await;
    let _ = answer.pc.close().await;
}
