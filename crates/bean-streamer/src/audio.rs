//! Audio side of the relay: parse the RTSP audio track from the SDP, pick a
//! codec strategy (pass G.711/Opus through, or transcode AAC → PCMA), and turn
//! raw RTP payloads into samples for the WebRTC track.
//!
//! Design rules (D33.9):
//! * Audio is best-effort — every parse/decode failure is a dropped packet, never
//!   a broken stream. The video path must keep working regardless.
//! * No new C dependencies: AAC → PCM uses symphonia (pure Rust), a-law encoding
//!   is a port of the classic G.711 `linear2alaw`, resampling is linear
//!   interpolation (8 kHz speech, acceptable for camera audio).
//! * Preference: pass the camera's own codec through when the browser speaks it
//!   (Opus > PCMA > PCMU); only AAC forces transcoding.

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_AAC, CodecParameters, Decoder, DecoderOptions};

/// PCMA output rate — G.711 a-law is always 8 kHz mono.
const PCMA_CLOCK_RATE: u32 = 8_000;

/// Nanoseconds per PCMA sample (one byte) at 8 kHz: 125 µs.
const NS_PER_PCMA_SAMPLE: u64 = 1_000_000_000 / (PCMA_CLOCK_RATE as u64);

/// The audio codec the camera advertises for one payload type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SdpAudioCodec {
    Pcmu,
    Pcma,
    Opus,
    /// AAC (RFC 3640, `MPEG4-GENERIC`). `config` is the AudioSpecificConfig
    /// bytes from the `config=` fmtp parameter; the AU-header field widths come
    /// from `sizelength=`/`indexlength=`.
    Aac {
        config: Vec<u8>,
        au_size_bits: u32,
        au_index_bits: u32,
    },
}

/// The `m=audio` media section of the camera SDP, resolved enough to SETUP it.
#[derive(Debug, Clone)]
pub struct SdpAudioTrack {
    pub payload_type: u8,
    pub control_url: String,
    pub codec: SdpAudioCodec,
    pub clock_rate: u32,
    pub channels: u16,
}

/// Converts one incoming audio RTP payload into the bytes the WebRTC track
/// expects. `Err` means "drop this packet and warn" — never fatal.
pub enum AudioIngest {
    /// Camera codec == browser codec: forward payloads verbatim.
    PassThrough,
    /// Camera sends AAC: decode → mono → 8 kHz → a-law (PCMA).
    AacToPcma(AacToPcma),
}

impl AudioIngest {
    pub fn ingest(&mut self, payload: &[u8]) -> Result<Vec<u8>, String> {
        match self {
            Self::PassThrough => Ok(payload.to_vec()),
            Self::AacToPcma(state) => state.ingest(payload),
        }
    }
}

/// Maps a camera codec onto the ingest strategy. `Ok(None)` = pass-through.
pub fn ingest_for_codec(codec: &SdpAudioCodec) -> Result<Option<AudioIngest>, String> {
    match codec {
        SdpAudioCodec::Pcmu | SdpAudioCodec::Pcma | SdpAudioCodec::Opus => Ok(None),
        SdpAudioCodec::Aac {
            config,
            au_size_bits,
            au_index_bits,
        } => AacToPcma::new(config, *au_size_bits, *au_index_bits)
            .map(|state| Some(AudioIngest::AacToPcma(state))),
    }
}

/// AAC (RFC 3640 `MPEG4-GENERIC`) → PCMA transcoder, built on symphonia.
pub struct AacToPcma {
    decoder: Box<dyn Decoder>,
    au_size_bits: u32,
    au_index_bits: u32,
    resampler: Option<LinearResampler>,
}

impl AacToPcma {
    pub fn new(config: &[u8], au_size_bits: u32, au_index_bits: u32) -> Result<Self, String> {
        if config.len() < 2 {
            return Err("AAC AudioSpecificConfig shorter than 2 bytes".to_owned());
        }
        let mut params = CodecParameters::new();
        params
            .for_codec(CODEC_TYPE_AAC)
            .with_extra_data(config.to_vec().into_boxed_slice());
        let decoder = symphonia::default::get_codecs()
            .make(&params, &DecoderOptions::default())
            .map_err(|e| format!("create AAC decoder: {e}"))?;
        Ok(Self {
            decoder,
            au_size_bits,
            au_index_bits,
            resampler: None,
        })
    }

    fn ingest(&mut self, payload: &[u8]) -> Result<Vec<u8>, String> {
        let au = parse_aac_first_au(payload, self.au_size_bits, self.au_index_bits)?;
        // symphonia's AAC decoder reads the raw AU (no ADTS wrapper needed).
        let packet = symphonia::core::formats::Packet::new_from_slice(1, 0, 0, au);
        let decoded = self
            .decoder
            .decode(&packet)
            .map_err(|e| format!("AAC decode: {e}"))?;
        let capacity = decoded.capacity();
        let spec = *decoded.spec();
        let mut sample_buf = SampleBuffer::<i16>::new(capacity as u64, spec);
        sample_buf.copy_interleaved_ref(decoded);
        let mono = downmix_to_mono(sample_buf.samples(), spec.channels.count())?;
        let resampler = self
            .resampler
            .get_or_insert_with(|| LinearResampler::new(spec.rate));
        let resampled = resampler.process(&mono);
        Ok(i16_slice_to_alaw(&resampled))
    }
}

/// Extracts the first AU of an RFC 3640 AAC-hbr payload. Only the first AU is
/// used; cameras send one AU per packet in practice.
fn parse_aac_first_au(
    payload: &[u8],
    au_size_bits: u32,
    _au_index_bits: u32, // the index field is irrelevant: only the first AU is read
) -> Result<&[u8], String> {
    if payload.len() < 2 {
        return Err("AAC payload too short for AU header".to_owned());
    }
    let header_bits = u16::from_be_bytes([payload[0], payload[1]]) as usize;
    if header_bits == 0 {
        return Err("AAC AU-headers-length is zero".to_owned());
    }
    if !header_bits.is_multiple_of(8) {
        return Err(format!(
            "AAC AU-headers-length {header_bits} is not a byte multiple"
        ));
    }
    let header_bytes = 2 + header_bits / 8;
    if payload.len() <= header_bytes {
        return Err("AAC AU data missing after header".to_owned());
    }
    let header = &payload[2..header_bytes];
    let needed = (au_size_bits as usize).div_ceil(8);
    if header.len() < needed {
        return Err("AAC AU size field truncated".to_owned());
    }
    let size = read_bits_be(header, au_size_bits)? as usize;
    if size == 0 {
        return Err("AAC AU size is zero".to_owned());
    }
    let data = &payload[header_bytes..];
    if size > data.len() {
        return Err(format!("AAC AU size {size} exceeds payload {}", data.len()));
    }
    Ok(&data[..size])
}

/// Reads `nbits` (≤ 24) MSB-first from the start of `bytes`.
fn read_bits_be(bytes: &[u8], nbits: u32) -> Result<u32, String> {
    if nbits == 0 || nbits > 24 {
        return Err(format!("unsupported AU field width {nbits}"));
    }
    let mut acc: u32 = 0;
    let mut consumed = 0u32;
    for &byte in bytes {
        for bit in (0..8).rev() {
            if consumed == nbits {
                return Ok(acc);
            }
            acc = (acc << 1) | u32::from((byte >> bit) & 1);
            consumed += 1;
        }
    }
    if consumed < nbits {
        return Err("AU header field truncated".to_owned());
    }
    Ok(acc)
}

/// Averages interleaved channels down to mono. 1 or 2 channels supported
/// (symphonia's AAC-LC decoder is restricted to ≤ 2 anyway).
fn downmix_to_mono(samples: &[i16], channels: usize) -> Result<Vec<f32>, String> {
    match channels {
        1 => Ok(samples.iter().map(|s| f32::from(*s) / 32768.0).collect()),
        2 => {
            if !samples.len().is_multiple_of(2) {
                return Err("stereo sample count is odd".to_owned());
            }
            Ok(samples
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| (f32::from(pair[0]) + f32::from(pair[1])) / 2.0 / 32768.0)
                .collect())
        }
        n => Err(format!("unsupported channel count {n}")),
    }
}

/// Streaming linear resampler from `in_rate` Hz mono to 8 kHz. Keeps the last
/// input sample of each chunk so interpolation is continuous across packets.
struct LinearResampler {
    /// Input samples consumed per output sample (in_rate / 8000).
    step: f64,
    /// Absolute input-stream position (in samples) of the next output sample.
    pos: f64,
    /// Total input samples consumed so far — the absolute position of the next
    /// input sample, which anchors the carried-over `prev` sample.
    consumed: u64,
    /// Last input sample of the previous chunk (None before the first chunk).
    prev: Option<f32>,
}

impl LinearResampler {
    fn new(in_rate: u32) -> Self {
        Self {
            step: f64::from(in_rate.max(1)) / f64::from(PCMA_CLOCK_RATE),
            pos: 0.0,
            consumed: 0,
            prev: None,
        }
    }

    fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if input.is_empty() {
            return Vec::new();
        }
        // The window may start with the previous chunk's last sample; `base` is
        // the absolute stream position of window[0] so `pos` stays comparable
        // across chunks.
        let (window, base): (Vec<f32>, i64) = match self.prev.take() {
            Some(prev) => {
                let mut window = Vec::with_capacity(input.len() + 1);
                window.push(prev);
                window.extend_from_slice(input);
                (window, self.consumed as i64 - 1)
            }
            None => (input.to_vec(), self.consumed as i64),
        };
        let mut out = Vec::with_capacity((input.len() as f64 / self.step) as usize + 1);
        loop {
            let idx = self.pos.floor();
            let rel = idx as i64 - base;
            // The right neighbour must be inside the window; otherwise the next
            // chunk (which starts with this chunk's last sample) continues.
            if rel < 0 || rel >= window.len() as i64 - 1 {
                break;
            }
            let frac = (self.pos - idx) as f32;
            let a = window[rel as usize];
            let b = window[rel as usize + 1];
            out.push(a + (b - a) * frac);
            self.pos += self.step;
        }
        self.consumed += input.len() as u64;
        self.prev = Some(input[input.len() - 1]);
        out
    }
}

/// ITU G.711 a-law encoder — port of Sun g711.c `linear2alaw` (same code as
/// sox/CPython audioop: 13-bit input, `seg_aend` spans 0x1F..0xFFF; the
/// 0x3F..0x1FFF table is u-law's `seg_uend` and must NOT be used here).
/// Takes 16-bit linear PCM, shifts to 13 bits internally.
fn linear2alaw(sample: i16) -> u8 {
    const SEG_AEND: [i16; 8] = [0x1F, 0x3F, 0x7F, 0xFF, 0x1FF, 0x3FF, 0x7FF, 0xFFF];
    const SEG_SHIFT: u32 = 4;
    const QUANT_MASK: i16 = 0xF;

    let mut pcm = sample >> 3; // 16-bit → 13-bit
    let mask: u8 = if pcm >= 0 { 0xD5 } else { 0x55 };
    if pcm < 0 {
        pcm = -pcm - 1;
    }
    let mut seg = 0usize;
    while seg < 8 && pcm > SEG_AEND[seg] {
        seg += 1;
    }
    if seg >= 8 {
        return 0x7F ^ mask;
    }
    let mut aval = (seg as u8) << SEG_SHIFT;
    if seg < 2 {
        aval |= ((pcm >> 1) & QUANT_MASK) as u8;
    } else {
        aval |= ((pcm >> seg) & QUANT_MASK) as u8;
    }
    aval ^ mask
}

fn i16_slice_to_alaw(samples: &[f32]) -> Vec<u8> {
    samples
        .iter()
        .map(|s| linear2alaw(pcm_from_unit(*s)))
        .collect()
}

/// Clamps a unit-scale sample back to 16-bit linear PCM.
fn pcm_from_unit(sample: f32) -> i16 {
    let scaled = sample * 32768.0;
    scaled.clamp(-32768.0, 32767.0) as i16
}

/// Nanoseconds of PCMA audio produced by `len` a-law bytes (8 kHz, 1 byte/sample).
pub fn pcma_duration_ns(len: usize) -> u64 {
    len as u64 * NS_PER_PCMA_SAMPLE
}

/// Parses the `m=audio` media section out of an RTSP DESCRIBE SDP. Returns
/// `None` when the camera has no usable audio track (video-only, never fatal).
/// Preference: pass-through first (Opus > PCMA > PCMU), AAC last.
pub fn parse_sdp_audio_track(sdp: &str, describe_url: &str) -> Option<SdpAudioTrack> {
    let mut in_audio = false;
    let mut session_control: Option<String> = None;
    let mut audio_control: Option<String> = None;
    let mut audio_payload_types: Vec<u8> = Vec::new();
    // (payload type, "NAME/CLOCK[/CHANNELS]" upper-cased) — audio section only.
    let mut rtpmaps: Vec<(u8, String)> = Vec::new();
    // (payload type, fmtp parameter string) — audio section only.
    let mut fmtps: Vec<(u8, String)> = Vec::new();

    for line in sdp.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("a=control:") {
            let value = rest.trim();
            if in_audio {
                if audio_control.is_none() {
                    audio_control = Some(value.to_owned());
                }
            } else if session_control.is_none() {
                session_control = Some(value.to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("m=audio") {
            in_audio = true;
            if audio_payload_types.is_empty() {
                audio_payload_types.extend(
                    rest.split_whitespace()
                        .skip(2) // port and transport
                        .filter_map(|token| token.parse::<u8>().ok()),
                );
            }
        } else if in_audio && let Some(rest) = line.strip_prefix("a=rtpmap:") {
            if let Some((pt, codec)) = rest.split_once(' ')
                && let Ok(pt) = pt.trim().parse::<u8>()
            {
                rtpmaps.push((pt, codec.trim().to_ascii_uppercase()));
            }
        } else if in_audio && let Some(rest) = line.strip_prefix("a=fmtp:") {
            if let Some((pt, params)) = rest.split_once(' ')
                && let Ok(pt) = pt.trim().parse::<u8>()
            {
                fmtps.push((pt, params.trim().to_owned()));
            }
        } else if line.starts_with("m=") {
            in_audio = false;
        }
    }

    if audio_payload_types.is_empty() {
        return None;
    }

    // Resolve every payload type to a supported codec, keeping SDP order.
    let mut candidates: Vec<SdpAudioTrack> = Vec::new();
    for pt in audio_payload_types {
        let Some((codec, clock_rate, channels)) = codec_for_payload_type(pt, &rtpmaps, &fmtps)
        else {
            continue;
        };
        let control = audio_control
            .clone()
            .or_else(|| session_control.clone())
            .unwrap_or_else(|| "*".to_owned());
        candidates.push(SdpAudioTrack {
            payload_type: pt,
            control_url: crate::rtsp_client::resolve_control_url(describe_url, &control),
            codec,
            clock_rate,
            channels,
        });
    }

    fn rank(codec: &SdpAudioCodec) -> u8 {
        match codec {
            SdpAudioCodec::Opus => 0,
            SdpAudioCodec::Pcma => 1,
            SdpAudioCodec::Pcmu => 2,
            SdpAudioCodec::Aac { .. } => 3, // transcoding = last resort
        }
    }
    candidates
        .into_iter()
        .min_by_key(|track| rank(&track.codec))
}

/// Resolves one SDP payload type to a supported codec. Returns
/// `(codec, clock_rate, channels)` or `None` for codecs we do not handle
/// (e.g. `telephone-event`) or malformed rtpmaps.
fn codec_for_payload_type(
    pt: u8,
    rtpmaps: &[(u8, String)],
    fmtps: &[(u8, String)],
) -> Option<(SdpAudioCodec, u32, u16)> {
    // Static payload types (RFC 3551) need no rtpmap.
    let rtpmap = rtpmaps
        .iter()
        .find(|(candidate, _)| *candidate == pt)
        .map(|(_, codec)| codec.clone());
    let (name, clock_rate, channels) = match rtpmap {
        Some(codec) => {
            let mut parts = codec.split('/');
            let name = parts.next()?.to_owned();
            let clock_rate = parts.next()?.parse::<u32>().ok()?;
            let channels = parts
                .next()
                .and_then(|c| c.parse::<u16>().ok())
                .unwrap_or(1);
            (name, clock_rate, channels)
        }
        None => match pt {
            0 => ("PCMU".to_owned(), 8_000, 1),
            8 => ("PCMA".to_owned(), 8_000, 1),
            _ => return None,
        },
    };

    let codec = match name.as_str() {
        "OPUS" => SdpAudioCodec::Opus,
        "PCMA" => SdpAudioCodec::Pcma,
        "PCMU" => SdpAudioCodec::Pcmu,
        "MPEG4-GENERIC" => {
            let params = fmtps
                .iter()
                .find(|(candidate, _)| *candidate == pt)
                .map(|(_, params)| params.as_str())?;
            let config_hex = fmtp_param(params, "config")?;
            let config = hex::decode(config_hex).ok()?;
            let au_size_bits = fmtp_param(params, "sizelength")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(13);
            let au_index_bits = fmtp_param(params, "indexlength")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(3);
            SdpAudioCodec::Aac {
                config,
                au_size_bits,
                au_index_bits,
            }
        }
        _ => return None,
    };
    Some((codec, clock_rate, channels))
}

/// Extracts `key=value` from an `a=fmtp` parameter string (`;`-separated).
fn fmtp_param<'a>(params: &'a str, key: &str) -> Option<&'a str> {
    params.split(';').map(str::trim).find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        name.trim().eq_ignore_ascii_case(key).then(|| value.trim())
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    #[test]
    fn returns_none_without_audio_section() {
        let sdp = "v=0\r\na=control:*\r\nm=video 0 RTP/AVP 96\r\n\
            a=rtpmap:96 H264/90000\r\na=control:trackID=0\r\n";
        assert!(parse_sdp_audio_track(sdp, "rtsp://192.168.1.20/live").is_none());
    }

    #[test]
    fn prefers_static_pcma_and_resolves_control() {
        let sdp = "v=0\r\na=control:*\r\nm=video 0 RTP/AVP 96\r\na=rtpmap:96 H264/90000\r\n\
            a=control:trackID=0\r\nm=audio 0 RTP/AVP 8 0 101\r\n\
            a=rtpmap:101 telephone-event/8000\r\na=control:trackID=1\r\n";
        let track = parse_sdp_audio_track(sdp, "rtsp://192.168.1.20:554/live").expect("track");
        assert_eq!(track.payload_type, 8);
        assert_eq!(track.codec, SdpAudioCodec::Pcma);
        assert_eq!(track.clock_rate, 8_000);
        assert_eq!(track.channels, 1);
        assert_eq!(track.control_url, "rtsp://192.168.1.20:554/live/trackID=1");
    }

    #[test]
    fn prefers_pass_through_over_transcode() {
        let sdp = "m=audio 0 RTP/AVP 96 8\r\n\
            a=rtpmap:96 MPEG4-GENERIC/44100/2\r\n\
            a=fmtp:96 profile-level-id=1;mode=AAC-hbr;config=1210;sizelength=13;indexlength=3\r\n\
            a=control:*\r\n";
        let track = parse_sdp_audio_track(sdp, "rtsp://192.168.1.20/live").expect("track");
        assert_eq!(track.payload_type, 8, "PCMA must beat AAC (pass-through)");
    }

    #[test]
    fn parses_aac_fmtp_config() {
        let sdp = "m=audio 0 RTP/AVP 97\r\na=rtpmap:97 MPEG4-GENERIC/44100/2\r\n\
            a=fmtp:97 profile-level-id=1;mode=AAC-hbr;config=1210;sizelength=13;indexlength=3\r\n\
            a=control:trackID=1\r\n";
        let track = parse_sdp_audio_track(sdp, "rtsp://192.168.1.20/live").expect("track");
        assert_eq!(track.payload_type, 97);
        assert_eq!(track.clock_rate, 44_100);
        assert_eq!(track.channels, 2);
        match track.codec {
            SdpAudioCodec::Aac {
                config,
                au_size_bits,
                au_index_bits,
            } => {
                assert_eq!(config, vec![0x12, 0x10]);
                assert_eq!(au_size_bits, 13);
                assert_eq!(au_index_bits, 3);
            }
            other => panic!("expected AAC, got {other:?}"),
        }
    }

    #[test]
    fn parses_opus_with_rtpmap() {
        let sdp = "m=audio 0 RTP/AVP 96\r\na=rtpmap:96 OPUS/48000/2\r\na=control:*\r\n";
        let track = parse_sdp_audio_track(sdp, "rtsp://192.168.1.20/live").expect("track");
        assert_eq!(track.codec, SdpAudioCodec::Opus);
        assert_eq!(track.clock_rate, 48_000);
        assert_eq!(track.channels, 2);
    }

    #[test]
    fn unknown_codecs_are_skipped() {
        let sdp = "m=audio 0 RTP/AVP 96\r\na=rtpmap:96 L16/44100/2\r\na=control:*\r\n";
        assert!(parse_sdp_audio_track(sdp, "rtsp://192.168.1.20/live").is_none());
    }

    #[test]
    fn extracts_first_au_from_rfc3640_payload() {
        // AU-headers-length = 16 bits; one AU header: size=16, index=0.
        let mut payload = vec![0u8, 16];
        // 13 bits size = 16 → 0b0000000010000, 3 bits index = 0
        // → concatenated 0b0000000010000000 → bytes 0x00 0x80.
        payload.extend_from_slice(&[0x00, 0x80]);
        payload.extend_from_slice(&[0xAA; 16]);
        payload.extend_from_slice(&[0xFF; 4]); // trailing bytes beyond first AU
        let au = parse_aac_first_au(&payload, 13, 3).expect("au");
        assert_eq!(au, &[0xAA; 16]);
    }

    #[test]
    fn rejects_malformed_aac_payloads() {
        assert!(parse_aac_first_au(&[0u8], 13, 3).is_err());
        let zero = [0u8, 0]; // headers-length 0
        assert!(parse_aac_first_au(&zero, 13, 3).is_err());
        // size 32 but only 4 bytes of data (13-bit 32 + 3-bit 0 = 0x01 0x00)
        let mut payload = vec![0u8, 16, 0x01, 0x00];
        payload.extend_from_slice(&[0u8; 4]);
        assert!(parse_aac_first_au(&payload, 13, 3).is_err());
    }

    #[test]
    fn alaw_matches_known_values() {
        // Anchors cross-checked against the Sun g711.c reference (sox/audioop).
        assert_eq!(linear2alaw(0), 0xD5, "a-law silence is 0xD5");
        assert_eq!(linear2alaw(-1), 0x55);
        assert_eq!(linear2alaw(i16::MAX), 0xAA, "max positive is the top code");
        assert_eq!(linear2alaw(i16::MIN), 0x2A, "max negative mirrors the top");
        // Segment boundary: 13-bit 31 (0x1F) is the last code of segment 0;
        // 13-bit 32 starts segment 1 (quantizer restarts at 0).
        assert_eq!(linear2alaw(31 * 8), 0xDA);
        assert_eq!(linear2alaw(32 * 8), 0xC5);
    }

    #[test]
    fn alaw_distinct_across_segment_boundary() {
        // Segment 0 ends at 13-bit 0x3F (16-bit 511); segment 1 starts above it.
        assert_ne!(linear2alaw(504), linear2alaw(520));
        // Deep in segment 7 the code saturates before the top.
        assert_eq!(linear2alaw(32256), linear2alaw(32767));
    }

    #[test]
    fn resampler_decimates_constant_signal_exactly() {
        let mut resampler = LinearResampler::new(48_000);
        let input = vec![0.5f32; 1024];
        let out = resampler.process(&input);
        assert!(!out.is_empty());
        for sample in &out {
            assert!((sample - 0.5).abs() < 1e-6, "constant must stay constant");
        }
        let out2 = resampler.process(&input);
        assert!(!out2.is_empty(), "state must carry across chunks");
    }

    #[test]
    fn resampler_output_rate_matches_step() {
        let mut resampler = LinearResampler::new(44_100);
        let total_in = 44_100; // 1 second of audio
        let mut produced = 0usize;
        let mut remaining = total_in;
        while remaining > 0 {
            let chunk = remaining.min(1024);
            let input = vec![0f32; chunk];
            produced += resampler.process(&input).len();
            remaining -= chunk;
        }
        // Linear resampling: 1 s in → ~8000 samples out (±1 frame tolerance).
        assert!(
            (7_999..=8_001).contains(&produced),
            "expected ~8000 samples, got {produced}"
        );
    }

    #[test]
    fn pcma_duration_is_125us_per_byte() {
        assert_eq!(pcma_duration_ns(8), 1_000_000); // 8 samples = 1 ms
        assert_eq!(pcma_duration_ns(0), 0);
    }
}
