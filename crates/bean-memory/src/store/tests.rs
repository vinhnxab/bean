//! Test hợp đồng của [`MemoryStore`](super::MemoryStore) và bản PostgreSQL
//! (M33: SQLite đã bị xoá, PostgreSQL là store bền vững duy nhất).
//!
//! # Vì sao tách thành thư mục riêng
//!
//! Trước đây 579 dòng test nằm cuối `store.rs`, chồng lên các module thật. Tách ra đây
//! giữ file sản phẩm chỉ còn code chạy thật, và khiến một điểm trở nên hiển nhiên:
//!
//! # Ràng buộc bất biến
//!
//! Mỗi test bên dưới chạy trên **mọi** bản cài đặt còn tồn tại. Đây là cách duy nhất
//! giữ được ràng buộc "các bản phải cùng ngữ nghĩa" — nếu chỉ test một bản, một lỗi
//! chỉ xảy ra ở `MemoryStore` (dùng cho **mọi** test vòng lặp agent) sẽ không bao giờ
//! bị phát hiện. Leg PostgreSQL tự bỏ qua khi không có DB (xem `pg::open`).

// Test thì được phép `unwrap` — nguyên tắc "không panic trong code sản phẩm"
// (agents.md mục 0.8) không áp dụng cho test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use bean_types::{Message, ToolCall};

/// Một lượt "đọc file" hoàn chỉnh: user → assistant(gọi tool) → tool result.
fn tool_round(index: usize, filler: &str) -> Vec<Message> {
    let id = format!("c{index}");
    vec![
        Message::user(format!("{filler} câu hỏi {index}")),
        Message::assistant(
            None,
            vec![ToolCall::new(
                id.clone(),
                "probe",
                serde_json::json!({ "n": index }),
            )],
        ),
        Message::tool(id, format!("{filler} kết quả {index}")),
    ]
}

// Test tách theo ranh giới nghiệp vụ (`tests/*.rs`); nhóm mới → module mới,
// đừng nhét vào file này (trần 1000 dòng được `tests/architecture.rs` đo thật).
mod confirm;
mod messages;
mod parity;
mod pg;
mod project_allow;
mod session;
mod work;
