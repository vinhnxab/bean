//! # bean-legal
//!
//! Domain **pháp lý** (M42) — bộ tool agent dùng để làm việc với sổ hồ sơ,
//! hạn kê khai và chứng từ:
//!
//! | Tool | Risk | Tag RBAC | Việc |
//! |---|---|---|---|
//! | `legal_deadlines` | `Safe` | `legal-read` | Tính hạn kê khai/nộp thuế VN từ một ngày mốc |
//! | `legal_check_invoice` | `Safe` | `legal-read` | Đối chiếu hình thức hóa đơn sổ kế toán với NĐ 123/TT78 |
//! | `legal_doc_draft` | `Confirm` | `legal-draft` | Tạo **hồ sơ pháp lý nháp** (hợp đồng/giấy phép/biên bản) |
//!
//! # Bất biến của domain (D39.x)
//!
//! * **Agent không bao giờ duyệt hồ sơ.** Tool chỉ tạo `draft`; `draft → active`
//!   là hành động người dùng thật qua REST step-up (mật khẩu). Không tồn tại
//!   tool approve (D39.3) — giống đăng sổ kế toán (D38.3).
//! * **Bean không tư vấn pháp lý ràng buộc.** Output tool luôn nói rõ kết luận
//!   mang tính tham khảo; văn bản agent soạn chỉ là nháp chờ duyệt.
//! * Hạn kê khai tính **điểm trong thời gian** từ tham số `as_of` (mặc định
//!   hôm nay), KHÔNG lưu DB (D39.2) — là nghiệp vụ đọc thuần, chạy lại bao giờ
//!   cũng ra cùng kết quả.
//! * Kiểm chứng từ chỉ **hình thức** (MST, mức thuế, tổng tiền, trường bắt
//!   buộc) — không thay được cơ quan thuế; hóa đơn ghi sổ vẫn qua validate
//!   nghiệp vụ ở store M41.
//! * Hồ sơ hết hiệu lực chỉ ĐÁNH DẤU `expired`/`terminated`, không xoá bao giờ
//!   (D39.4) — hồ sơ công ty lưu trữ ≥ 10 năm (NĐ 41/2018).
#![forbid(unsafe_code)]

mod deadlines;
mod doc_draft;
mod invoice_check;

// REST (bean-web) dùng chung logic tool — một nguồn chân lý, không copy.
pub use deadlines::legal_deadlines;
pub use deadlines::{LegalDeadline, deadlines_for};
pub use doc_draft::legal_doc_draft;
pub use invoice_check::invoice_form_issues;
pub use invoice_check::legal_check_invoice;
