//! Stateful H.264 depacketizer (RFC 6184): RTP packets in, Annex-B access units out.
//!
//! Scope: single-NAL packets and FU-A fragmentation, one SSRC, no jitter buffer
//! (TCP interleaved delivery is already ordered). SPS/PPS are cached and inserted
//! ahead of IDR frames that lack them inline so the browser decoder can start.

use crate::rtp_h264::{H264PayloadKind, RtpHeader, classify_h264_payload};

/// Four-byte Annex-B start code; safe for the H264 payloader's NAL scanner.
pub const START_CODE: [u8; 4] = [0, 0, 0, 1];

pub const NAL_IDR: u8 = 5;
pub const NAL_SPS: u8 = 7;
pub const NAL_PPS: u8 = 8;

#[derive(Debug)]
struct Fragment {
    nal_type: u8,
    header: u8,
    data: Vec<u8>,
}

/// Per-SSRC depacketizer state. Feed every RTP video packet in arrival order.
#[derive(Debug, Default)]
pub struct H264Depacketizer {
    next_seq: Option<u16>,
    fragment: Option<Fragment>,
    /// Annex-B NAL units accumulated for the access unit in progress.
    pending: Vec<u8>,
    pending_timestamp: u32,
    started: bool,
    pending_has_slice: bool,
    pending_has_idr: bool,
    pending_has_sps: bool,
    sps: Option<Vec<u8>>,
    pps: Option<Vec<u8>>,
}

impl H264Depacketizer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Push one RTP packet. Returns zero or more completed frames as
    /// `(rtp_timestamp, annexb_bytes)`; at most two per packet (one flushed by a
    /// timestamp change, one by the marker bit).
    pub fn push(&mut self, rtp: &RtpHeader<'_>) -> Result<Vec<(u32, Vec<u8>)>, &'static str> {
        let payload = rtp.payload;
        if payload.is_empty() {
            return Ok(Vec::new());
        }

        // STAP-A: NAL type 24 — aggregation of multiple NAL units, each prefixed
        // by a 2-byte big-endian length. Common from WebRTC browsers.
        if payload[0] & 0x1f == 24 {
            let mut completed = Vec::new();
            let mut i = 1usize;
            while i + 2 <= payload.len() {
                let len = u16::from_be_bytes([payload[i], payload[i + 1]]) as usize;
                i += 2;
                if len == 0 || i + len > payload.len() {
                    break;
                }
                let nal_bytes = &payload[i..i + len];
                let nal_type = nal_bytes[0] & 0x1f;
                self.append_nal(nal_type, nal_bytes);
                i += len;
            }
            if rtp.marker
                && let Some(frame) = self.flush_frame()
            {
                completed.push((rtp.timestamp, frame));
            }
            return Ok(completed);
        }

        let kind = classify_h264_payload(payload)?;

        let contiguous = self
            .next_seq
            .is_none_or(|expected| rtp.sequence_number == expected);
        self.next_seq = Some(rtp.sequence_number.wrapping_add(1));
        if !contiguous {
            // Lost packets make the fragment in progress and the partial frame unusable.
            self.drop_pending();
        }

        let mut completed = Vec::new();
        if self.started && rtp.timestamp != self.pending_timestamp {
            let previous = self.pending_timestamp;
            if let Some(frame) = self.flush_frame() {
                completed.push((previous, frame));
            }
        }
        self.pending_timestamp = rtp.timestamp;
        self.started = true;

        match kind {
            H264PayloadKind::SingleNal { nal_type, bytes } => {
                self.fragment = None;
                self.append_nal(nal_type, bytes);
            }
            H264PayloadKind::Fragment {
                nal_type,
                start,
                end,
                bytes,
            } => {
                if start {
                    // Reconstruct the NAL header: FU indicator carries F/NRI bits.
                    let header = (rtp.payload[0] & 0xE0) | nal_type;
                    self.fragment = Some(Fragment {
                        nal_type,
                        header,
                        data: bytes.to_vec(),
                    });
                } else if let Some(frag) = self.fragment.as_mut() {
                    if frag.nal_type == nal_type {
                        frag.data.extend_from_slice(bytes);
                    } else {
                        self.fragment = None;
                    }
                }
                if end && let Some(frag) = self.fragment.take() {
                    let mut nal = Vec::with_capacity(frag.data.len() + 1);
                    nal.push(frag.header);
                    nal.extend_from_slice(&frag.data);
                    self.append_nal(frag.nal_type, &nal);
                }
            }
        }

        if rtp.marker
            && let Some(frame) = self.flush_frame()
        {
            completed.push((rtp.timestamp, frame));
        }
        Ok(completed)
    }

    fn append_nal(&mut self, nal_type: u8, nal: &[u8]) {
        match nal_type {
            NAL_SPS => {
                self.sps = Some(nal.to_vec());
                self.pending_has_sps = true;
            }
            NAL_PPS => self.pps = Some(nal.to_vec()),
            NAL_IDR => {
                self.pending_has_slice = true;
                self.pending_has_idr = true;
            }
            1..=4 => self.pending_has_slice = true,
            _ => {}
        }
        self.pending.extend_from_slice(&START_CODE);
        self.pending.extend_from_slice(nal);
    }

    fn flush_frame(&mut self) -> Option<Vec<u8>> {
        self.fragment = None;
        if !self.pending_has_slice {
            // Parameter-set-only accumulation: already cached, nothing to emit.
            self.drop_pending();
            return None;
        }
        let mut frame = Vec::new();
        if self.pending_has_idr
            && !self.pending_has_sps
            && let (Some(sps), Some(pps)) = (self.sps.as_ref(), self.pps.as_ref())
        {
            frame.extend_from_slice(&START_CODE);
            frame.extend_from_slice(sps);
            frame.extend_from_slice(&START_CODE);
            frame.extend_from_slice(pps);
        }
        frame.extend_from_slice(&self.pending);
        self.drop_pending();
        Some(frame)
    }

    fn drop_pending(&mut self) {
        self.pending.clear();
        self.pending_has_slice = false;
        self.pending_has_idr = false;
        self.pending_has_sps = false;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use crate::rtp_h264::parse_rtp;

    fn packet(seq: u16, ts: u32, marker: bool, payload: &[u8]) -> Vec<u8> {
        let mut p = Vec::with_capacity(12 + payload.len());
        p.push(0x80);
        p.push(if marker { 0xE0 } else { 0x60 });
        p.extend_from_slice(&seq.to_be_bytes());
        p.extend_from_slice(&ts.to_be_bytes());
        p.extend_from_slice(&[0, 0, 0, 1]);
        p.extend_from_slice(payload);
        p
    }

    fn push(d: &mut H264Depacketizer, buf: &[u8]) -> Vec<(u32, Vec<u8>)> {
        let rtp = parse_rtp(buf).expect("valid rtp");
        d.push(&rtp).expect("depacketize")
    }

    #[test]
    fn fu_a_fragments_assemble_with_reconstructed_header() {
        let mut d = H264Depacketizer::new();
        // FU indicator 0x7c (F=0, NRI=3, type 28); FU header 0x85 = S=1, E=0, type=5.
        assert!(push(&mut d, &packet(0, 3000, false, &[0x7c, 0x85, 0xaa, 0xbb])).is_empty());
        // FU header 0x45 = S=0, E=1, type=5; marker ends the access unit.
        let out = push(&mut d, &packet(1, 3000, true, &[0x7c, 0x45, 0xcc]));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].0, 3000);
        assert_eq!(out[0].1, [0, 0, 0, 1, 0x65, 0xaa, 0xbb, 0xcc]);
    }

    #[test]
    fn timestamp_change_completes_previous_frame() {
        let mut d = H264Depacketizer::new();
        assert!(push(&mut d, &packet(0, 100, false, &[0x41, 0x01])).is_empty());
        let out = push(&mut d, &packet(1, 200, false, &[0x41, 0x02]));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].0, 100);
        assert_eq!(out[0].1, [0, 0, 0, 1, 0x41, 0x01]);
        let out = push(&mut d, &packet(2, 200, true, &[0x41, 0x03]));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].1, [0, 0, 0, 1, 0x41, 0x02, 0, 0, 0, 1, 0x41, 0x03]);
    }

    #[test]
    fn sps_pps_cached_and_inserted_before_idr() {
        let mut d = H264Depacketizer::new();
        // SPS/PPS as their own parameter-set-only access unit: cached, not emitted.
        assert!(push(&mut d, &packet(0, 10, false, &[0x67, 0x64, 0x00])).is_empty());
        assert!(push(&mut d, &packet(1, 10, true, &[0x68, 0xeb])).is_empty());
        // IDR in a new access unit without inline parameter sets.
        let out = push(&mut d, &packet(2, 20, true, &[0x65, 0x11]));
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].1,
            [
                0, 0, 0, 1, 0x67, 0x64, 0x00, // cached SPS
                0, 0, 0, 1, 0x68, 0xeb, // cached PPS
                0, 0, 0, 1, 0x65, 0x11, // IDR slice
            ]
        );
    }

    #[test]
    fn inline_parameter_sets_are_not_duplicated() {
        let mut d = H264Depacketizer::new();
        assert!(push(&mut d, &packet(0, 10, false, &[0x67, 0x64, 0x00])).is_empty());
        assert!(push(&mut d, &packet(1, 10, false, &[0x68, 0xeb])).is_empty());
        let out = push(&mut d, &packet(2, 10, true, &[0x65, 0x11]));
        assert_eq!(out.len(), 1);
        let frame = &out[0].1;
        assert_eq!(frame.iter().filter(|&&b| b == 0x67).count(), 1);
        assert!(frame.starts_with(&[0, 0, 0, 1, 0x67]));
    }

    #[test]
    fn sequence_gap_drops_partial_fragment_and_frame() {
        let mut d = H264Depacketizer::new();
        assert!(push(&mut d, &packet(0, 3000, false, &[0x7c, 0x85, 0xaa])).is_empty());
        // Seq jumps 0 -> 2: the fragment chain is broken, frame must not contain it.
        let out = push(&mut d, &packet(2, 3000, true, &[0x41, 0x02]));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].1, [0, 0, 0, 1, 0x41, 0x02]);
    }

    #[test]
    fn orphan_fragment_continuation_is_ignored() {
        let mut d = H264Depacketizer::new();
        let out = push(&mut d, &packet(0, 3000, true, &[0x7c, 0x45, 0xcc]));
        assert!(out.is_empty());
    }

    #[test]
    fn stap_a_aggregates_multiple_nals() {
        let mut d = H264Depacketizer::new();
        // STAP-A: type 24, then [len][SPS][len][PPS], marker ends access unit.
        let sps = [0x67, 0x42, 0x00, 0x1e];
        let pps = [0x68, 0xeb];
        let mut payload = Vec::new();
        payload.push(0x18); // STAP-A
        payload.extend_from_slice(&(sps.len() as u16).to_be_bytes());
        payload.extend_from_slice(&sps);
        payload.extend_from_slice(&(pps.len() as u16).to_be_bytes());
        payload.extend_from_slice(&pps);

        let mut rtp = Vec::with_capacity(12 + payload.len());
        rtp.push(0x80);
        rtp.push(0xE0); // marker
        rtp.extend_from_slice(&0u16.to_be_bytes());
        rtp.extend_from_slice(&1000u32.to_be_bytes());
        rtp.extend_from_slice(&0u32.to_be_bytes());
        rtp.extend_from_slice(&payload);

        let rtp_hdr = parse_rtp(&rtp).expect("valid rtp");
        let out = d.push(&rtp_hdr).expect("depacketize");
        // SPS+PPS only, no slice → parameter-set-only, not emitted.
        assert!(out.is_empty());

        // IDR in new packet, same timestamp, marker flushes with cached SPS/PPS.
        let idr = [0x65, 0x11];
        let mut idr_rtp = Vec::with_capacity(12 + idr.len());
        idr_rtp.push(0x80);
        idr_rtp.push(0xE0);
        idr_rtp.extend_from_slice(&1u16.to_be_bytes());
        idr_rtp.extend_from_slice(&1000u32.to_be_bytes());
        idr_rtp.extend_from_slice(&0u32.to_be_bytes());
        idr_rtp.extend_from_slice(&idr);

        let idr_hdr = parse_rtp(&idr_rtp).expect("valid rtp");
        let out = d.push(&idr_hdr).expect("depacketize");
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].1,
            [
                0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1e, // cached SPS
                0, 0, 0, 1, 0x68, 0xeb, // cached PPS
                0, 0, 0, 1, 0x65, 0x11, // IDR
            ]
        );
    }
}
