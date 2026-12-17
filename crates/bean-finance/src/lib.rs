//! # bean-finance
//!
//! Domain **kế toán** (M41) — bộ tool agent dùng để làm việc với sổ:
//!
//! | Tool | Risk | Tag RBAC | Việc |
//! |---|---|---|---|
//! | `finance_report` | `Safe` | `finance-read` | Cân đối số phát sinh, lãi/lỗ, ngân sách so thực tế |
//! | `finance_entry_draft` | `Confirm` | `finance-write` | Tạo **bút toán nháp** |
//! | `finance_invoice_draft` | `Confirm` | `finance-write` | Nhập **hóa đơn** đầu vào/đầu ra |
//!
//! # Bất biến của domain (D38.x)
//!
//! * **Agent không bao giờ đăng sổ.** Tool chỉ tạo `draft`; `draft → posted` là
//!   hành động người dùng thật qua REST step-up (mật khẩu). Không tồn tại tool
//!   nào chuyển trạng thái posted — duyệt nằm ngoài tầm với của model.
//! * Mọi validate nghiệp vụ (cân Nợ/Có, tỷ giá theo ngày, MST, mức thuế, trùng
//!   chứng từ) nằm ở **store** (`bean-memory::traits::FinanceStore`) — tool chỉ
//!   chuyển tham số, không tự kiểm lại, nên luật có đúng một nguồn.
//! * Số tiền là số nguyên ở đơn vị nhỏ nhất của đồng tiền (`bean_types::config::
//!   finance_minor_exponent`): VND → đồng, USD → cent. Model phải nói rõ đơn vị;
//!   output tool luôn ghi kèm tiền tệ để không nhầm.
#![forbid(unsafe_code)]

mod entry_draft;
mod invoice_draft;
mod report;

pub use entry_draft::finance_entry_draft;
pub use invoice_draft::finance_invoice_draft;
pub use report::finance_report;
