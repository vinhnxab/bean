//! Feeds a REAL captured Chrome offer (tests/fixtures/chrome_offer.sdp) through
//! `handle_offer` and inspects the answer. Run with:
//!   cargo test --test chrome_offer -- --nocapture
//! The fixture was captured with headless Chrome on this machine; candidates in
//! it are mDNS `.local` host candidates, exactly what the real browser sends.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use bean_streamer::webrtc::handle_offer;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chrome_offer_produces_usable_answer() {
    let offer_sdp = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/chrome_offer.sdp"
    ))
    .expect("read chrome_offer.sdp fixture");

    let answer = tokio::time::timeout(Duration::from_secs(15), handle_offer(&offer_sdp, None))
        .await
        .expect("handle_offer must return (gathering must not hang)")
        .expect("server handle_offer");

    let video_rejected = answer
        .answer_sdp
        .lines()
        .any(|l| l.starts_with("m=video 0"));
    assert!(
        !video_rejected,
        "answer REJECTED the video section — Chrome would have no transport:\n{}",
        answer.answer_sdp
    );

    let candidates: Vec<&str> = answer
        .answer_sdp
        .lines()
        .filter(|l| l.starts_with("a=candidate:"))
        .collect();
    assert!(
        !candidates.is_empty(),
        "answer carries no ICE candidates:\n{}",
        answer.answer_sdp
    );
    for line in &candidates {
        assert!(
            !line.contains(".local"),
            "answer leaked an mDNS hostname candidate: {line}"
        );
    }

    let chosen_h264: Vec<&str> = answer
        .answer_sdp
        .lines()
        .filter(|l| l.contains("H264"))
        .collect();
    eprintln!("=== chosen H264 lines ===\n{}\n", chosen_h264.join("\n"));
    eprintln!("=== answer candidates ===\n{}\n", candidates.join("\n"));
    eprintln!("=== full answer ===\n{}", answer.answer_sdp);

    assert!(
        !chosen_h264.is_empty(),
        "no H264 codec was negotiated — camera frames would have no codec"
    );

    let _ = answer.pc.close().await;
}
