//! # bean-crm
//!
//! Domain **CRM giai đoạn 1** (M43, D40) — bộ tool agent dùng để làm việc với
//! danh bạ và lịch sử tiếp xúc:
//!
//! | Tool | Risk | Tag RBAC | Việc |
//! |---|---|---|---|
//! | `crm_lookup` | `Safe` | `crm-read` | Tra liên hệ theo tên/công ty/email + lượt tiếp xúc gần nhất |
//! | `crm_log_touch` | `Confirm` | `crm-write` | Ghi một lượt tiếp xúc (tạo liên hệ mới nếu chưa có) |
//! | `crm_archive_contact` | `Confirm` | `crm-write` | Lưu trữ liên hệ (không xoá) |
//!
//! # Bất biến của domain (D40 — không thương lượng)
//!
//! * **Không tool liệt kê toàn bộ danh bạ.** `crm_lookup` chỉ tra theo truy
//!   vấn; bulk-read toàn sổ là rò rỉ dữ liệu khách hàng chờ xảy ra.
//! * **Không tool xoá.** Liên hệ chỉ ĐÁNH DẤU `archived` (D39.4/D40); lịch sử
//!   tiếp xúc sống nguyên vẹn.
//! * **Không tool gửi ra ngoài.** Không email, không webhook, không đăng bài
//!   từ CRM trong giai đoạn 1 — mọi đường gửi tự động phải qua duyệt riêng.
//! * **Dữ liệu khách là không tin cậy.** Ghi chú do người dùng/model dán từ
//!   email/web có thể chứa prompt injection; UI hiển thị dạng văn bản thuần,
//!   output tool không nhúng nội dung khách vào chỉ dẫn.
//! * **PII tối thiểu.** Chỉ lưu name/company/email/phone/notes — không sinh
//!   số giấy tờ, số tài khoản, địa chỉ nhà.
#![forbid(unsafe_code)]

mod archive;
mod lookup;
mod reminders;
mod touch;

// REST (bean-web) dùng chung tool constructors — một nguồn chân lý.
pub use archive::crm_archive_contact;
pub use lookup::crm_lookup;
pub use reminders::{FollowupDeps, crm_followup_reminders, run_tick};
pub use touch::crm_log_touch;
