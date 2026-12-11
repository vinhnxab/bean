//! Minimal, pure RTP/H.264 packet inspection helpers for the future ingest boundary.
//!
//! This intentionally does not implement RTSP interleaved TCP, jitter/reordering,
//! depacketization, SPS/PPS negotiation, or forwarding to a WebRTC track.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RtpHeader<'a> {
    pub marker: bool,
    pub payload_type: u8,
    pub sequence_number: u16,
    pub timestamp: u32,
    pub ssrc: u32,
    pub payload: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum H264PayloadKind<'a> {
    SingleNal {
        nal_type: u8,
        bytes: &'a [u8],
    },
    /// RFC 6184 FU-A fragment. `start`/`end` describe fragment boundaries; assembling
    /// multiple fragments requires per-SSRC state and is not performed here.
    Fragment {
        nal_type: u8,
        start: bool,
        end: bool,
        bytes: &'a [u8],
    },
}

pub fn parse_rtp(packet: &[u8]) -> Result<RtpHeader<'_>, &'static str> {
    if packet.len() < 12 {
        return Err("RTP packet shorter than fixed header");
    }
    let version = packet[0] >> 6;
    if version != 2 {
        return Err("unsupported RTP version");
    }
    let padding = packet[0] & 0x20 != 0;
    let extension = packet[0] & 0x10 != 0;
    let csrc_count = (packet[0] & 0x0f) as usize;
    let mut payload_offset = 12usize
        .checked_add(csrc_count.checked_mul(4).ok_or("RTP CSRC overflow")?)
        .ok_or("RTP header overflow")?;
    if payload_offset > packet.len() {
        return Err("truncated RTP CSRC list");
    }
    if extension {
        if packet.len() < payload_offset + 4 {
            return Err("truncated RTP extension header");
        }
        let extension_words =
            u16::from_be_bytes([packet[payload_offset + 2], packet[payload_offset + 3]]) as usize;
        payload_offset = payload_offset
            .checked_add(4)
            .and_then(|n| n.checked_add(extension_words.checked_mul(4)?))
            .ok_or("RTP extension length overflow")?;
        if payload_offset > packet.len() {
            return Err("truncated RTP extension data");
        }
    }
    let payload_end = if padding {
        let count = *packet.last().ok_or("missing RTP padding count")? as usize;
        if count == 0 || count > packet.len().saturating_sub(payload_offset) {
            return Err("invalid RTP padding");
        }
        packet.len() - count
    } else {
        packet.len()
    };
    if payload_end < payload_offset {
        return Err("RTP padding overlaps header");
    }

    Ok(RtpHeader {
        marker: packet[1] & 0x80 != 0,
        payload_type: packet[1] & 0x7f,
        sequence_number: u16::from_be_bytes([packet[2], packet[3]]),
        timestamp: u32::from_be_bytes([packet[4], packet[5], packet[6], packet[7]]),
        ssrc: u32::from_be_bytes([packet[8], packet[9], packet[10], packet[11]]),
        payload: &packet[payload_offset..payload_end],
    })
}

pub fn classify_h264_payload(payload: &[u8]) -> Result<H264PayloadKind<'_>, &'static str> {
    let first = *payload.first().ok_or("empty H.264 RTP payload")?;
    let nal_type = first & 0x1f;
    match nal_type {
        1..=23 => Ok(H264PayloadKind::SingleNal {
            nal_type,
            bytes: payload,
        }),
        28 => {
            if payload.len() < 2 {
                return Err("truncated FU-A payload");
            }
            let fu_header = payload[1];
            let reconstructed_type = fu_header & 0x1f;
            if reconstructed_type == 0 || reconstructed_type >= 24 {
                return Err("invalid FU-A NAL type");
            }
            Ok(H264PayloadKind::Fragment {
                nal_type: reconstructed_type,
                start: fu_header & 0x80 != 0,
                end: fu_header & 0x40 != 0,
                bytes: &payload[2..],
            })
        }
        24..=27 | 29..=31 => Err("unsupported H.264 aggregation or packetization mode"),
        _ => Err("invalid H.264 NAL type"),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    #[test]
    fn parses_basic_rtp_header() {
        let packet = [0x80, 0xe0, 0x12, 0x34, 0, 0, 0, 9, 0, 0, 0, 7, 0x65, 1, 2];
        let rtp = parse_rtp(&packet).unwrap();
        assert!(rtp.marker);
        assert_eq!(rtp.payload_type, 96);
        assert_eq!(rtp.sequence_number, 0x1234);
        assert_eq!(rtp.timestamp, 9);
        assert_eq!(rtp.ssrc, 7);
        assert_eq!(rtp.payload, &[0x65, 1, 2]);
    }

    #[test]
    fn rejects_truncated_header_and_padding() {
        assert!(parse_rtp(&[0x80; 11]).is_err());
        let packet = [0xa0, 96, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0x65, 0];
        assert!(parse_rtp(&packet).is_err());
    }

    #[test]
    fn identifies_single_nal_and_fu_a_fragments() {
        assert!(matches!(
            classify_h264_payload(&[0x65, 1]),
            Ok(H264PayloadKind::SingleNal { nal_type: 5, .. })
        ));
        assert!(matches!(
            classify_h264_payload(&[0x7c, 0x85, 1, 2]),
            Ok(H264PayloadKind::Fragment {
                nal_type: 5,
                start: true,
                end: false,
                ..
            })
        ));
        assert!(classify_h264_payload(&[0x7c]).is_err());
        assert!(classify_h264_payload(&[0x78, 1]).is_err());
    }
}
