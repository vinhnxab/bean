//! Relay RTSP H.264 → WebRTC (M35, đa camera từ cameras.toml).
//!
//! Tách bạch hai vai trò trong cùng crate:
//!
//! * **Thư viện media** (`rtsp`, `rtsp_client`, `rtp_h264`, `h264`, `session`,
//!   `webrtc`) — pipeline thuần, không phụ thuộc bean.
//! * **Tool agent** (`tool`) — `streamer_status`/`streamer_control` cho bean: gọi
//!   `streamerctl` để điều khiển dịch vụ. Binary dịch vụ chạy tách tiến trình qua
//!   systemd --user (xem `scripts/streamerctl`); bean không nhúng server media vào
//!   tiến trình chính.

pub mod audio;
pub mod cameras;
pub mod h264;
pub mod live;
pub mod rtp_h264;
pub mod rtsp;
pub mod rtsp_client;
pub mod session;
pub mod tool;
pub mod webrtc;

pub use tool::{
    LiveControlParams, LiveStatusParams, StreamerControlParams, StreamerCtl, StreamerStatusParams,
    live_control, live_status, streamer_control, streamer_status,
};

/// Cài `CryptoProvider` mặc định của rustls là **ring** — đúng provider
/// `webrtc-dtls` khai báo trong Cargo.toml của nó. Phải gọi tường minh vì build
/// workspace hợp nhất feature: graph có thể bật cả `ring` lẫn `aws-lc-rs` trên
/// cùng rustls 0.23, khi đó rustls không tự chọn được và panic lúc DTLS
/// Idempotent — lần gọi sau bị từ chối và bỏ qua.
#[allow(deprecated)] // ring thiếu thuật toán hậu lượng tử — nhưng webrtc-dtls 0.10
// bắt buộc feature `ring` của rustls và bản dựng crate đơn lẻ
// không có aws-lc-rs; ring là lựa chọn duy nhất khả dĩ. Bỏ
// allow này khi webrtc-rs chuyển provider.
pub fn ensure_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}
