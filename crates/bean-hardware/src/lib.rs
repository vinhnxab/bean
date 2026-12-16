//! Giám sát phần cứng máy đang chạy Bean — **chỉ đọc** (M39).
//!
//! # Mô hình
//!
//! ```text
//! Sampler (task nền, tick 30s mặc định)
//!   ├─ đọc /proc, /sys          → spawn_blocking (file I/O)
//!   ├─ chạy chương trình ngoài  → argv CỐ ĐỊNH, không shell (D14.5)
//!   │    (df, nvidia-smi, smartctl, systemctl)
//!   ├─ ghi mẫu vào PostgreSQL   → bean_db::DbPool (bảng hw_samples, retention)
//!   ├─ đánh giá rule cảnh báo   → alerts::Engine (thuần, test bằng FixedClock)
//!   │    └─ chỉ severity High mới gửi qua AlertSink (D14.11)
//!   └─ cập nhật HardwareHandle  → snapshot mới nhất cho tool + REST
//! ```
//!
//! # Nguyên tắc bất di bất dịch
//!
//! * **Không có đường điều khiển**: không tool ghi, không endpoint ghi, không
//!   hành động (quạt, ép xung, kill tiến trình). Mọi thứ ở đây chỉ đọc.
//! * **Thiếu nguồn ⇒ `unavailable` kèm lý do, KHÔNG BAO GIỜ trả 0** (bài học
//!   K26 — instabox là container, nhiều `/sys` sẽ thiếu; 0% pin hoặc 0°C là
//!   dữ liệu giả). Các trường `Option`, UI hiện "—".
//! * Chương trình ngoài: argv cố định, timeout + `kill_on_drop`, cắt output ở
//!   ranh giới UTF-8, parse như dữ liệu không tin cậy (không unwrap).
//! * Chuỗi do thiết bị trả về (model, serial) phải qua whitelist/sanitize trước
//!   khi xuất hiện trong snapshot; tin cảnh báo chỉ gồm trường whitelist.
//! * Sampler không phụ thuộc bean-core/Router — chỉ nhận `Arc<dyn AlertSink>`
//!   qua constructor (DIP); lỗi gửi chỉ log, không làm hỏng sampler (D14.12).
//!
//! # RBAC
//!
//! Tool `hardware_status` gắn tag `HARDWARE_TAG` (`"hardware-read"`),
//! `Risk::Safe`, chỉ đăng ký khi `[hardware].enabled`. Không expose qua cổng
//! MCP server (M25).

#![forbid(unsafe_code)]

pub mod alerts;
pub mod clock;
pub mod disks;
pub mod external;
pub mod gpu;
pub mod power;
pub mod procfs;
pub mod sampler;
pub mod series;
pub mod services;
pub mod smart;
pub mod store;
pub mod tool;
pub mod types;

// Re-export các kiểu wiring chính (serve.rs, bean-web) cho gọn chữ ký.
pub use sampler::{FiringKeys, HardwareHandle, HardwareShared, SamplerDeps, SamplerTask, spawn};
