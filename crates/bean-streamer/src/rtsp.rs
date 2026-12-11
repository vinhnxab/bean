//! Pure protocol-boundary helpers for a future, read-only RTSP ingest module.
//!
//! This module does not open sockets, authenticate, issue RTSP commands, or connect to a camera.

use std::net::IpAddr;

use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RtspEndpoint {
    pub host: String,
    pub port: u16,
    /// Path and query only; never contains user information.
    pub path_and_query: String,
}

/// Validate an RTSP endpoint without accepting credentials embedded in its URL.
/// Callers must obtain secrets separately via a hidden runtime prompt once an ingest
/// implementation exists; never stringify/log a credential-bearing URL.
pub fn parse_endpoint(input: &str) -> Result<RtspEndpoint, &'static str> {
    let url = Url::parse(input).map_err(|_| "invalid RTSP URL")?;
    if url.scheme() != "rtsp" {
        return Err("only the rtsp:// scheme is supported; RTSPS is not implemented");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("credentials must not be embedded in the RTSP URL");
    }
    let host = url.host_str().ok_or("RTSP URL must include a host")?;
    let port = url.port().unwrap_or(554);
    let path = if url.path().is_empty() {
        "/"
    } else {
        url.path()
    };
    let path_and_query = match url.query() {
        Some(query) => format!("{path}?{query}"),
        None => path.to_owned(),
    };
    Ok(RtspEndpoint {
        host: host.to_owned(),
        port,
        path_and_query,
    })
}

/// Reject endpoints which resolve syntactically to public addresses. This is a guardrail,
/// not DNS resolution or a complete SSRF defense; network ingest is not enabled in this MVP.
pub fn is_private_or_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn parses_plain_rtsp_endpoint_and_default_port() {
        let endpoint = parse_endpoint("rtsp://192.168.1.20/live?channel=1").unwrap();
        assert_eq!(endpoint.host, "192.168.1.20");
        assert_eq!(endpoint.port, 554);
        assert_eq!(endpoint.path_and_query, "/live?channel=1");
    }

    #[test]
    fn rejects_credentials_in_url() {
        assert!(parse_endpoint("rtsp://operator:secret@192.168.1.20/live").is_err());
    }

    #[test]
    fn rejects_unsupported_scheme() {
        assert!(parse_endpoint("rtsps://192.168.1.20/live").is_err());
        assert!(parse_endpoint("http://192.168.1.20/live").is_err());
    }

    #[test]
    fn private_ip_guardrail_handles_ipv4_and_ipv6() {
        assert!(is_private_or_loopback_ip(Ipv4Addr::new(10, 0, 0, 1).into()));
        assert!(is_private_or_loopback_ip(Ipv4Addr::LOCALHOST.into()));
        assert!(!is_private_or_loopback_ip(Ipv4Addr::new(8, 8, 8, 8).into()));
        assert!(is_private_or_loopback_ip(Ipv6Addr::LOCALHOST.into()));
        assert!(!is_private_or_loopback_ip(
            "2001:4860:4860::8888".parse().unwrap()
        ));
    }
}
