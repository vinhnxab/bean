//! Kiểu dữ liệu public của REST/WebSocket.
//!
//! Đây là nguồn duy nhất cho binding TypeScript; không định nghĩa song song trong web UI.
//! Được tách theo domain để giữ mỗi module gọn dưới 600 dòng (SRP).

mod auth;
mod core;
mod crm;
mod finance;
mod hardware;
mod legal;
mod media;
mod settings;
mod system;
mod work;
mod ws;

pub use auth::*;
pub use core::*;
pub use crm::*;
pub use finance::*;
pub use hardware::*;
pub use legal::*;
pub use media::*;
pub use settings::*;
pub use system::*;
pub use work::*;
pub use ws::*;

/// Tên cookie phiên đăng nhập.
pub const SESSION_COOKIE: &str = "bean_session";
