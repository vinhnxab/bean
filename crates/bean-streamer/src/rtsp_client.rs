//! Minimal async RTSP 1.0 client: read-only ingest of one H.264 video track
//! over RTP/AVP/TCP with RFC 4571 interleaved framing.
//!
//! Secrets are supplied at runtime through [`CredentialSource`]; they are never
//! embedded in URLs, logs, error messages, or `Debug` output.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use base64::Engine as _;
use log::warn;
use md5::{Digest as _, Md5};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpStream, lookup_host};
use tokio::sync::mpsc;

use crate::audio::SdpAudioTrack;
use crate::rtsp::{RtspEndpoint, is_private_or_loopback_ip};

const MAX_LINE_BYTES: usize = 8 * 1024;
const MAX_HEADER_LINES: usize = 128;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_KEEPALIVE_SECS: u64 = 25;

/// Errors are self-contained and never carry credential material.
#[derive(Debug)]
pub enum RtspError {
    Io(std::io::Error),
    Protocol(&'static str),
    Status { code: u16, reason: String },
    Auth(String),
    Closed,
}

impl fmt::Display for RtspError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RtspError::Io(e) => write!(f, "camera network I/O: {e}"),
            RtspError::Protocol(m) => write!(f, "RTSP protocol: {m}"),
            RtspError::Status { code, reason } => write!(f, "camera status {code}: {reason}"),
            RtspError::Auth(m) => write!(f, "camera authentication: {m}"),
            RtspError::Closed => write!(f, "camera closed the connection"),
        }
    }
}

impl std::error::Error for RtspError {}

impl From<std::io::Error> for RtspError {
    fn from(value: std::io::Error) -> Self {
        RtspError::Io(value)
    }
}

/// Camera credentials. `Debug` is manual so the password never reaches logs.
pub struct Credentials {
    pub username: String,
    password: String,
}

impl Credentials {
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            password: password.into(),
        }
    }

    fn password(&self) -> &str {
        &self.password
    }
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

/// Source of credentials, invoked at most once per client when the camera
/// challenges us. Implementations must prompt privately and never log secrets.
pub trait CredentialSource: Send + Sync {
    fn credentials(&self)
    -> Pin<Box<dyn Future<Output = Result<Credentials, String>> + Send + '_>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthChallenge {
    Basic {
        realm: String,
    },
    Digest {
        realm: String,
        nonce: String,
        qop: Option<String>,
        opaque: Option<String>,
    },
}

fn split_params(input: &str) -> Vec<(String, String)> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for ch in input.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                current.push(ch);
            }
            ',' if !in_quotes => items.push(std::mem::take(&mut current)),
            _ => current.push(ch),
        }
    }
    items.push(current);
    items
        .into_iter()
        .filter_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            Some((
                key.trim().to_ascii_lowercase(),
                value.trim().trim_matches('"').to_string(),
            ))
        })
        .collect()
}

pub fn parse_www_authenticate(header: &str) -> Result<AuthChallenge, &'static str> {
    let mut parts = header.trim().splitn(2, char::is_whitespace);
    let scheme = parts.next().unwrap_or_default().to_ascii_lowercase();
    let params = split_params(parts.next().unwrap_or_default());
    let get = |name: &str| {
        params
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    match scheme.as_str() {
        "basic" => {
            let realm = get("realm").ok_or("Basic challenge missing realm")?;
            Ok(AuthChallenge::Basic { realm })
        }
        "digest" => {
            let realm = get("realm").ok_or("Digest challenge missing realm")?;
            let nonce = get("nonce").ok_or("Digest challenge missing nonce")?;
            Ok(AuthChallenge::Digest {
                realm,
                nonce,
                qop: get("qop"),
                opaque: get("opaque"),
            })
        }
        _ => Err("unsupported WWW-Authenticate scheme"),
    }
}

fn md5_hex(input: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

fn md5_hex_join(parts: &[&str]) -> String {
    md5_hex(&parts.join(":"))
}

pub fn basic_authorization(creds: &Credentials) -> String {
    let user = &creds.username;
    let pass = creds.password();
    let secret = format!("{user}:{pass}");
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(secret)
    )
}

pub fn digest_authorization(
    challenge: &AuthChallenge,
    method: &str,
    uri: &str,
    creds: &Credentials,
    nc: u32,
    cnonce: &str,
) -> Result<String, &'static str> {
    let AuthChallenge::Digest {
        realm,
        nonce,
        qop,
        opaque,
    } = challenge
    else {
        return Err("digest authorization requires a Digest challenge");
    };
    let ha1 = md5_hex_join(&[&creds.username, realm, creds.password()]);
    let ha2 = md5_hex_join(&[method, uri]);
    let qop_name = qop
        .as_deref()
        .and_then(|list| list.split(',').map(str::trim).find(|c| *c == "auth"));
    let response = match qop_name {
        Some("auth") => {
            let nc_hex = format!("{nc:08x}");
            md5_hex_join(&[&ha1, nonce, &nc_hex, cnonce, "auth", &ha2])
        }
        _ => md5_hex_join(&[&ha1, nonce, &ha2]),
    };
    let mut value = format!(
        "Digest username=\"{}\", realm=\"{}\", nonce=\"{}\", uri=\"{uri}\", response=\"{response}\"",
        creds.username, realm, nonce
    );
    if let Some("auth") = qop_name {
        value.push_str(&format!(", qop=auth, nc={nc:08x}, cnonce=\"{cnonce}\""));
    }
    if let Some(opaque) = opaque {
        value.push_str(&format!(", opaque=\"{opaque}\""));
    }
    Ok(value)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdpVideoTrack {
    pub payload_type: u8,
    pub control_url: String,
}

pub fn parse_sdp_video_track(sdp: &str, describe_url: &str) -> Result<SdpVideoTrack, &'static str> {
    let mut session_control: Option<String> = None;
    let mut media_control: Option<String> = None;
    let mut video_payload_types: Vec<u8> = Vec::new();
    let mut rtpmaps: Vec<(u8, String)> = Vec::new();
    let mut in_video = false;

    for line in sdp.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("a=control:") {
            let value = rest.trim();
            if in_video {
                if media_control.is_none() {
                    media_control = Some(value.to_owned());
                }
            } else if session_control.is_none() {
                session_control = Some(value.to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("m=video") {
            in_video = true;
            if video_payload_types.is_empty() {
                video_payload_types.extend(
                    rest.split_whitespace()
                        .skip(2) // port and transport
                        .filter_map(|token| token.parse::<u8>().ok()),
                );
            }
        } else if let Some(rest) = line.strip_prefix("a=rtpmap:") {
            if let Some((pt, codec)) = rest.split_once(' ')
                && let Ok(pt) = pt.trim().parse::<u8>()
            {
                rtpmaps.push((pt, codec.trim().to_ascii_uppercase()));
            }
        } else if line.starts_with("m=") {
            in_video = false;
        }
    }

    if video_payload_types.is_empty() {
        return Err("SDP has no m=video section");
    }
    let payload_type = video_payload_types
        .iter()
        .copied()
        .find(|pt| {
            rtpmaps
                .iter()
                .any(|(candidate, codec)| candidate == pt && codec.starts_with("H264"))
        })
        .or_else(|| video_payload_types.first().copied())
        .ok_or("video payload type missing")?;

    let control = media_control
        .clone()
        .or_else(|| session_control.clone())
        .unwrap_or_else(|| "*".to_owned());
    Ok(SdpVideoTrack {
        payload_type,
        control_url: resolve_control_url(describe_url, &control),
    })
}

/// Resolves an SDP control URL against the DESCRIBE URL. Shared with
/// `crate::audio::parse_sdp_audio_track`, which resolves the audio track the same way.
pub(crate) fn resolve_control_url(describe_url: &str, control: &str) -> String {
    if control == "*" || control.is_empty() {
        return describe_url.to_owned();
    }
    if control.starts_with("rtsp://") {
        return control.to_owned();
    }
    let base = describe_url.split('?').next().unwrap_or(describe_url);
    if let Some(rest) = control.strip_prefix('/') {
        if let Some(scheme_end) = base.find("://")
            && let Some(slash) = base[scheme_end + 3..].find('/')
        {
            let root = &base[..scheme_end + 3 + slash];
            return format!("{root}/{rest}");
        }
        return format!("{base}/{rest}");
    }
    if base.ends_with('/') {
        format!("{base}{control}")
    } else {
        format!("{base}/{control}")
    }
}

/// Audio side settled during handshake: the SDP track plus the interleaved TCP
/// channel the camera actually assigned (it may reassign what we asked for).
pub struct NegotiatedAudio {
    pub track: SdpAudioTrack,
    pub rtp_channel: u8,
}

/// Everything the handshake settled: the video track and, when the camera
/// offers audio, the audio track with its interleaved channel.
pub struct Negotiated {
    pub video: SdpVideoTrack,
    pub audio: Option<NegotiatedAudio>,
}

#[derive(Debug, Clone)]
pub struct RtspResponse {
    pub code: u16,
    pub reason: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl RtspResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub fn parse_response_head(lines: &[String]) -> Result<RtspResponse, &'static str> {
    let status = lines.first().ok_or("empty RTSP response")?;
    let mut parts = status.split_whitespace();
    let version = parts.next().ok_or("missing RTSP version")?;
    if !version.starts_with("RTSP/") {
        return Err("not an RTSP response");
    }
    let code = parts
        .next()
        .ok_or("missing RTSP status code")?
        .parse::<u16>()
        .map_err(|_| "invalid RTSP status code")?;
    let reason = parts.collect::<Vec<_>>().join(" ");
    let mut headers = Vec::new();
    for line in lines.iter().skip(1) {
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_owned(), value.trim().to_owned()));
        }
    }
    Ok(RtspResponse {
        code,
        reason,
        headers,
        body: Vec::new(),
    })
}

fn extract_session_seconds(session_header: &str) -> Option<u64> {
    session_header.split(';').find_map(|part| {
        part.trim()
            .strip_prefix("timeout=")
            .and_then(|value| value.trim().parse::<u64>().ok())
    })
}

enum Incoming {
    Response(RtspResponse),
    Interleaved { channel: u8, data: Vec<u8> },
}

pub enum RtspMessage {
    VideoRtp(Vec<u8>),
    AudioRtp(Vec<u8>),
    Response(RtspResponse),
}

struct ClientCore {
    base_uri: String,
    cseq: u32,
    session: Option<String>,
    credentials: Option<Credentials>,
    digest_nc: u32,
    cnonce: String,
    keepalive_secs: u64,
}

pub struct RtspClient {
    reader: BufReader<OwnedReadHalf>,
    writer: OwnedWriteHalf,
    core: ClientCore,
}

fn make_cnonce() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    md5_hex(&format!("{nanos}-{:x}", std::process::id()))
}

async fn read_byte(reader: &mut BufReader<OwnedReadHalf>) -> Result<u8, RtspError> {
    let mut byte = [0u8; 1];
    match reader.read_exact(&mut byte).await {
        Ok(_) => Ok(byte[0]),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Err(RtspError::Closed),
        Err(e) => Err(RtspError::Io(e)),
    }
}

/// Reads one RTSP response or interleaved frame. Only call from a task that is
/// never cancelled mid-read (dropping this mid-frame would desync the stream).
async fn read_incoming(reader: &mut BufReader<OwnedReadHalf>) -> Result<Incoming, RtspError> {
    let first = read_byte(reader).await?;
    if first == b'$' {
        let mut header = [0u8; 3];
        reader.read_exact(&mut header).await?;
        let length = u16::from_be_bytes([header[1], header[2]]) as usize;
        let mut data = vec![0u8; length];
        reader.read_exact(&mut data).await?;
        return Ok(Incoming::Interleaved {
            channel: header[0],
            data,
        });
    }

    let mut lines: Vec<String> = Vec::new();
    let mut current = vec![first];
    loop {
        let byte = read_byte(reader).await?;
        if byte == b'\n' {
            if current.last() == Some(&b'\r') {
                current.pop();
            }
            let line = String::from_utf8_lossy(&current).into_owned();
            current.clear();
            let blank = line.is_empty();
            lines.push(line);
            if blank {
                break;
            }
            if lines.len() > MAX_HEADER_LINES {
                return Err(RtspError::Protocol("RTSP response header too long"));
            }
        } else {
            current.push(byte);
            if current.len() > MAX_LINE_BYTES {
                return Err(RtspError::Protocol("RTSP line exceeds maximum length"));
            }
        }
    }

    let head_end = lines.len().saturating_sub(1);
    let mut response = parse_response_head(&lines[..head_end]).map_err(RtspError::Protocol)?;
    let content_length = response
        .header("Content-Length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        return Err(RtspError::Protocol("RTSP response body too large"));
    }
    if content_length > 0 {
        response.body = vec![0u8; content_length];
        reader.read_exact(&mut response.body).await?;
    }
    Ok(Incoming::Response(response))
}

impl RtspClient {
    /// Connects to a camera whose host resolves only to private/loopback addresses.
    pub async fn connect(endpoint: &RtspEndpoint) -> Result<Self, RtspError> {
        let resolved = lookup_host((endpoint.host.as_str(), endpoint.port)).await?;
        let addr = resolved
            .into_iter()
            .find(|a| is_private_or_loopback_ip(a.ip()))
            .ok_or(RtspError::Protocol(
                "camera host resolves only to public addresses; refusing to connect",
            ))?;
        let stream = match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr)).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(e)) => return Err(RtspError::Io(e)),
            Err(_) => {
                return Err(RtspError::Io(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "camera connect timeout",
                )));
            }
        };
        stream.set_nodelay(true)?;
        let (read_half, write_half) = stream.into_split();
        Ok(Self {
            reader: BufReader::new(read_half),
            writer: write_half,
            core: ClientCore {
                base_uri: format!(
                    "rtsp://{}:{}{}",
                    endpoint.host, endpoint.port, endpoint.path_and_query
                ),
                cseq: 0,
                session: None,
                credentials: None,
                digest_nc: 0,
                cnonce: make_cnonce(),
                keepalive_secs: DEFAULT_KEEPALIVE_SECS,
            },
        })
    }

    async fn send_request(
        &mut self,
        method: &str,
        uri: &str,
        extra: &[(&str, &str)],
    ) -> Result<(), RtspError> {
        self.core.cseq = self.core.cseq.saturating_add(1);
        let mut request = format!(
            "{method} {uri} RTSP/1.0\r\nCSeq: {}\r\nUser-Agent: bean-streamer\r\n",
            self.core.cseq
        );
        if let Some(session) = &self.core.session {
            request.push_str(&format!("Session: {session}\r\n"));
        }
        for (name, value) in extra {
            request.push_str(name);
            request.push_str(": ");
            request.push_str(value);
            request.push_str("\r\n");
        }
        request.push_str("\r\n");
        self.writer.write_all(request.as_bytes()).await?;
        self.writer.flush().await?;
        Ok(())
    }

    async fn read_response(&mut self) -> Result<RtspResponse, RtspError> {
        loop {
            match read_incoming(&mut self.reader).await? {
                Incoming::Interleaved { .. } => continue, // unexpected before PLAY; drop
                Incoming::Response(response) => return Ok(response),
            }
        }
    }

    /// One request/response round trip with a timeout. On timeout the whole
    /// connection is abandoned by the caller, so dropping the read mid-frame is fine.
    async fn exchange(
        &mut self,
        method: &str,
        uri: &str,
        extra: &[(&str, &str)],
    ) -> Result<RtspResponse, RtspError> {
        self.send_request(method, uri, extra).await?;
        match tokio::time::timeout(REQUEST_TIMEOUT, self.read_response()).await {
            Ok(inner) => inner,
            Err(_) => Err(RtspError::Io(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "camera did not answer in time",
            ))),
        }
    }

    fn expect_success(&self, response: RtspResponse) -> Result<RtspResponse, RtspError> {
        if (200..300).contains(&response.code) {
            Ok(response)
        } else if response.code == 401 {
            Err(RtspError::Auth(
                "camera rejected the supplied credentials".to_owned(),
            ))
        } else {
            Err(RtspError::Status {
                code: response.code,
                reason: response.reason.clone(),
            })
        }
    }

    async fn authenticated_request(
        &mut self,
        method: &str,
        uri: &str,
        extra: &[(&str, &str)],
        source: &dyn CredentialSource,
    ) -> Result<RtspResponse, RtspError> {
        let first = self.exchange(method, uri, extra).await?;
        if first.code != 401 {
            return self.expect_success(first);
        }
        let challenge_header = first
            .header("WWW-Authenticate")
            .ok_or(RtspError::Protocol("401 response without WWW-Authenticate"))?
            .to_owned();
        let challenge = parse_www_authenticate(&challenge_header).map_err(RtspError::Protocol)?;
        if self.core.credentials.is_none() {
            let creds = source.credentials().await.map_err(RtspError::Auth)?;
            self.core.credentials = Some(creds);
        }
        self.core.digest_nc = self.core.digest_nc.saturating_add(1);
        let nc = self.core.digest_nc;
        let authorization = {
            let creds = self
                .core
                .credentials
                .as_ref()
                .ok_or_else(|| RtspError::Auth("credentials unavailable".to_owned()))?;
            match &challenge {
                AuthChallenge::Basic { .. } => basic_authorization(creds),
                AuthChallenge::Digest { .. } => {
                    digest_authorization(&challenge, method, uri, creds, nc, &self.core.cnonce)
                        .map_err(RtspError::Protocol)?
                }
            }
        };
        let mut retry = extra.to_vec();
        retry.push(("Authorization", authorization.as_str()));
        let second = self.exchange(method, uri, &retry).await?;
        self.expect_success(second)
    }

    /// OPTIONS -> DESCRIBE (auth) -> SETUP video (+ audio, best-effort) -> PLAY.
    /// Returns both negotiated tracks; afterwards use [`RtspClient::into_play_stream`].
    pub async fn handshake(
        &mut self,
        source: &dyn CredentialSource,
    ) -> Result<Negotiated, RtspError> {
        // Borrowed locals instead of `&self.core.*`: async fn calls capture the
        // receiver exclusively, so arguments must not borrow from `self`.
        let base_uri = self.core.base_uri.clone();
        // Some cameras require OPTIONS first; a rejection here is not fatal.
        if let Err(error) = self.exchange("OPTIONS", &base_uri, &[]).await {
            match error {
                RtspError::Status { .. } | RtspError::Protocol(_) => {}
                other => return Err(other),
            }
        }

        let describe = self
            .authenticated_request(
                "DESCRIBE",
                &base_uri,
                &[("Accept", "application/sdp")],
                source,
            )
            .await?;
        let sdp = describe.body_text();
        let track =
            parse_sdp_video_track(&sdp, &self.core.base_uri).map_err(RtspError::Protocol)?;

        let setup = self
            .authenticated_request(
                "SETUP",
                &track.control_url,
                &[("Transport", "RTP/AVP/TCP;interleaved=0-1")],
                source,
            )
            .await?;
        let session_header = setup
            .header("Session")
            .ok_or(RtspError::Protocol("SETUP response without Session header"))?;
        let session_id = session_header
            .split(';')
            .next()
            .unwrap_or(session_header)
            .trim()
            .to_owned();
        if session_id.is_empty() {
            return Err(RtspError::Protocol("SETUP returned an empty session id"));
        }
        self.core.session = Some(session_id);
        if let Some(seconds) = extract_session_seconds(session_header) {
            self.core.keepalive_secs = (seconds / 2).clamp(5, 30);
        }

        // Audio is best-effort: parsed from the same DESCRIBE SDP, and any SETUP
        // failure here only degrades the session to video-only.
        let audio = match crate::audio::parse_sdp_audio_track(&sdp, &self.core.base_uri) {
            Some(audio_track) => match self.setup_audio(&audio_track, source).await {
                Ok(settled) => Some(settled),
                Err(error) => {
                    warn!("audio SETUP failed, continuing video-only: {error}");
                    None
                }
            },
            None => None,
        };

        self.authenticated_request("PLAY", &base_uri, &[], source)
            .await?;
        Ok(Negotiated {
            video: track,
            audio,
        })
    }

    /// SETUP for the audio track on interleaved channels 2-3. The camera may
    /// reassign the channels; the response `Transport` header is authoritative
    /// (defaults to our requested RTP channel 2 when it stays silent).
    async fn setup_audio(
        &mut self,
        audio_track: &SdpAudioTrack,
        source: &dyn CredentialSource,
    ) -> Result<NegotiatedAudio, RtspError> {
        let setup = self
            .authenticated_request(
                "SETUP",
                &audio_track.control_url,
                &[("Transport", "RTP/AVP/TCP;interleaved=2-3")],
                source,
            )
            .await?;
        let rtp_channel = setup
            .header("Transport")
            .and_then(|transport| {
                transport
                    .split(';')
                    .find_map(|part| part.trim().strip_prefix("interleaved="))
            })
            .and_then(|pair| pair.split('-').next())
            .and_then(|value| value.trim().parse::<u8>().ok())
            .unwrap_or(2);
        Ok(NegotiatedAudio {
            track: audio_track.clone(),
            rtp_channel,
        })
    }

    /// Splits the connection for the streaming phase: a dedicated reader task that
    /// is never cancelled mid-frame, plus an owned writer for keepalive/teardown.
    /// `audio_channel` is the interleaved channel carrying audio RTP (None = no
    /// audio was negotiated); channel 0 stays video and 1 stays RTCP (dropped).
    pub fn into_play_stream(
        self,
        audio_channel: Option<u8>,
    ) -> (RtspStream, tokio::task::JoinHandle<()>) {
        let (tx, rx) = mpsc::channel(64);
        let mut reader = self.reader;
        let task = tokio::spawn(async move {
            loop {
                match read_incoming(&mut reader).await {
                    Ok(Incoming::Interleaved { channel, data }) => {
                        // channel 0 is video RTP, 1 is RTCP (dropped); the audio
                        // channel — when negotiated — never overlaps those two.
                        if channel == 0 {
                            if tx.send(Ok(RtspMessage::VideoRtp(data))).await.is_err() {
                                break;
                            }
                        } else if Some(channel) == audio_channel
                            && tx.send(Ok(RtspMessage::AudioRtp(data))).await.is_err()
                        {
                            break;
                        }
                    }
                    Ok(Incoming::Response(response)) => {
                        if tx.send(Ok(RtspMessage::Response(response))).await.is_err() {
                            break;
                        }
                    }
                    Err(RtspError::Closed) => break, // normal end; receiver sees channel close
                    Err(e) => {
                        let _ = tx.send(Err(e)).await;
                        break;
                    }
                }
            }
        });
        (
            RtspStream {
                messages: rx,
                writer: RtspWriter {
                    writer: self.writer,
                    base_uri: self.core.base_uri,
                    session: self.core.session,
                    cseq: self.core.cseq,
                },
                keepalive_interval: Duration::from_secs(self.core.keepalive_secs),
            },
            task,
        )
    }
}

pub struct RtspStream {
    pub messages: mpsc::Receiver<Result<RtspMessage, RtspError>>,
    pub writer: RtspWriter,
    pub keepalive_interval: Duration,
}

/// Write side for the streaming phase: keepalives and teardown only.
pub struct RtspWriter {
    writer: OwnedWriteHalf,
    base_uri: String,
    session: Option<String>,
    cseq: u32,
}

impl RtspWriter {
    async fn send(&mut self, method: &str) -> Result<(), RtspError> {
        self.cseq = self.cseq.saturating_add(1);
        let mut request = format!(
            "{method} {} RTSP/1.0\r\nCSeq: {}\r\n",
            self.base_uri, self.cseq
        );
        if let Some(session) = &self.session {
            request.push_str(&format!("Session: {session}\r\n"));
        }
        request.push_str("\r\n");
        self.writer.write_all(request.as_bytes()).await?;
        self.writer.flush().await?;
        Ok(())
    }

    pub async fn send_keepalive(&mut self) -> Result<(), RtspError> {
        // GET_PARAMETER is the standard RTSP keepalive; responses are drained by the reader task.
        self.send("GET_PARAMETER").await
    }

    pub async fn send_teardown(&mut self) -> Result<(), RtspError> {
        self.send("TEARDOWN").await?;
        let _ = self.writer.shutdown().await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;

    #[test]
    fn digest_matches_rfc2617_example() {
        let challenge = AuthChallenge::Digest {
            realm: "testrealm@host.com".to_owned(),
            nonce: "dcd98b7102dd2f0e8b11d0f600bfb0c093".to_owned(),
            qop: Some("auth".to_owned()),
            opaque: Some("5ccc069c403ebaf9f0171e9517f40e41".to_owned()),
        };
        let creds = Credentials::new("Mufasa", "Circle Of Life");
        let value =
            digest_authorization(&challenge, "GET", "/dir/index.html", &creds, 1, "0a4f113b")
                .expect("digest");
        assert!(value.contains("response=\"6629fae49393a05397450978507c4ef1\""));
        assert!(value.contains("nc=00000001"));
        assert!(value.contains("cnonce=\"0a4f113b\""));
        assert!(value.contains("opaque=\"5ccc069c403ebaf9f0171e9517f40e41\""));
    }

    #[test]
    fn digest_without_qop_omits_nc_and_cnonce() {
        let challenge = AuthChallenge::Digest {
            realm: "r".to_owned(),
            nonce: "n".to_owned(),
            qop: None,
            opaque: None,
        };
        let creds = Credentials::new("u", "p");
        let value =
            digest_authorization(&challenge, "DESCRIBE", "rtsp://x/live", &creds, 7, "cc").unwrap();
        assert!(!value.contains("qop"));
        assert!(!value.contains("nc="));
        assert!(!value.contains("cnonce"));
    }

    #[test]
    fn basic_uses_rfc2617_example() {
        let creds = Credentials::new("Aladdin", "open sesame");
        assert_eq!(
            basic_authorization(&creds),
            "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ=="
        );
    }

    #[test]
    fn credentials_debug_hides_password() {
        let creds = Credentials::new("user", "hunter2");
        let rendered = format!("{creds:?}");
        assert!(rendered.contains("user"));
        assert!(!rendered.contains("hunter2"));
    }

    #[test]
    fn parses_quoted_and_unquoted_challenges() {
        let digest = parse_www_authenticate(
            "Digest realm=\"Cam\", nonce=abc123, qop=\"auth\", opaque=\"zz\"",
        )
        .expect("digest challenge");
        match digest {
            AuthChallenge::Digest {
                realm,
                nonce,
                qop,
                opaque,
            } => {
                assert_eq!(realm, "Cam");
                assert_eq!(nonce, "abc123");
                assert_eq!(qop.as_deref(), Some("auth"));
                assert_eq!(opaque.as_deref(), Some("zz"));
            }
            _ => panic!("expected digest challenge"),
        }
        let basic = parse_www_authenticate("Basic realm=\"Cam\"").expect("basic challenge");
        assert!(matches!(basic, AuthChallenge::Basic { .. }));
        assert!(parse_www_authenticate("NTLM whatever").is_err());
    }

    const SAMPLE_SDP: &str = "v=0\r\no=- 0 0 IN IP4 0.0.0.0\r\ns=Cam\r\nt=0 0\r\n\
        a=control:*\r\na=range:npt=0-\r\nm=video 0 RTP/AVP 96\r\n\
        a=rtpmap:96 H264/90000\r\na=fmtp:96 packetization-mode=1\r\na=control:trackID=0\r\n";

    #[test]
    fn parses_video_track_and_relative_control() {
        let track =
            parse_sdp_video_track(SAMPLE_SDP, "rtsp://192.168.1.20:554/live").expect("track");
        assert_eq!(track.payload_type, 96);
        assert_eq!(track.control_url, "rtsp://192.168.1.20:554/live/trackID=0");
    }

    #[test]
    fn control_star_and_absolute_urls_resolve() {
        let star = parse_sdp_video_track(
            &SAMPLE_SDP.replace("a=control:trackID=0", "a=control:*"),
            "rtsp://192.168.1.20/live",
        )
        .expect("track");
        assert_eq!(star.control_url, "rtsp://192.168.1.20/live");
        let absolute = parse_sdp_video_track(
            &SAMPLE_SDP.replace(
                "a=control:trackID=0",
                "a=control:rtsp://192.168.1.20/live/track0",
            ),
            "rtsp://192.168.1.20/live",
        )
        .expect("track");
        assert_eq!(absolute.control_url, "rtsp://192.168.1.20/live/track0");
    }

    #[test]
    fn prefers_h264_payload_type() {
        let sdp = "m=video 0 RTP/AVP 96 97\r\na=rtpmap:96 MP4V-ES/90000\r\n\
            a=rtpmap:97 H264/90000\r\na=control:*\r\n";
        let track = parse_sdp_video_track(sdp, "rtsp://192.168.1.20/live").expect("track");
        assert_eq!(track.payload_type, 97);
    }

    #[test]
    fn parses_response_head_with_headers() {
        let lines = vec![
            "RTSP/1.0 200 OK".to_owned(),
            "CSeq: 2".to_owned(),
            "Session: 71882654;timeout=30".to_owned(),
            "Content-Length: 4".to_owned(),
        ];
        let response = parse_response_head(&lines).expect("response");
        assert_eq!(response.code, 200);
        assert_eq!(response.reason, "OK");
        assert_eq!(response.header("session"), Some("71882654;timeout=30"));
        assert_eq!(response.header("CONTENT-LENGTH"), Some("4"));
        assert_eq!(
            extract_session_seconds(response.header("session").expect("session")),
            Some(30)
        );
    }

    #[test]
    fn rejects_non_rtsp_head() {
        let lines = vec!["HTTP/1.1 200 OK".to_owned()];
        assert!(parse_response_head(&lines).is_err());
    }
}
