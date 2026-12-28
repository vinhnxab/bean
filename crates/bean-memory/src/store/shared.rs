//! Hàm dùng chung cho **các** bản cài đặt ([`MemoryStore`](super::MemoryStore) và
//! [`PostgresStore`](super::PostgresStore)).
//!
//! # Vì sao tách khỏi [`super`]
//!
//! Đây là chỗ duy nhất các bản cài đặt cùng dùng: `title_from` (tên hiển thị phiên),
//! `slice_start`/`pg_limit` (cùng một nghĩa "lấy N message cuối"), và các phép đo
//! token cho compaction. Chúng **phải** giống nhau tuyệt đối — nếu lệch nhau thì một
//! test chỉ chạy trên `MemoryStore` sẽ không bắt được hành vi sai của PostgreSQL.
//!
//! Giữ chúng ở một chỗ khiến bất biến đó **hiện diện trong cấu trúc thư mục**: muốn
//! sửa cách cắt lịch sử thì có đúng một file phải đọc, thay vì phải nhớ "à, còn một
//! bản nữa ở trong thư mục postgres".

use bean_types::{Message, Role};

use super::CHARS_PER_TOKEN;

// ---------------------------------------------------------------------------
// Helper dùng chung cho cả hai bản cài đặt
// ---------------------------------------------------------------------------

/// Tiêu đề hiển thị trong UI, lấy từ **dòng đầu không rỗng** của tin đầu tiên do người
/// dùng gửi (agents.md mục 8.1). Trả `None` nếu message không phải của người dùng.
pub(crate) fn title_from(msg: &Message) -> Option<String> {
    if msg.role != Role::User {
        return None;
    }
    let text = msg.text.as_deref().unwrap_or_default();
    let first_line = text.lines().find(|line| !line.trim().is_empty())?;
    Some(truncate_chars(first_line.trim(), 60))
}

/// Cắt chuỗi tại **ranh giới ký tự** (agents.md mục 22.9) — không bao giờ panic với
/// tiếng Việt hay emoji.
pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// `before_seq` (1-based) ⇒ số phần tử cần giữ ở đầu danh sách.
pub(crate) fn seq_to_index(before_seq: Option<u64>, len: usize) -> usize {
    match before_seq {
        Some(seq) => (seq.saturating_sub(1) as usize).min(len),
        None => len,
    }
}

/// Vị trí bắt đầu của cửa sổ `limit` phần tử cuối (`limit = 0` ⇒ từ đầu).
pub(crate) fn slice_start(upper: usize, limit: usize) -> usize {
    if limit == 0 {
        0
    } else {
        upper.saturating_sub(limit)
    }
}

/// `LIMIT` cho PostgreSQL: hợp đồng API là `0` = "không giới hạn", nhưng PG từ chối
/// `LIMIT` âm nên dùng cận trên của BIGINT. Bắt buộc dùng ở mọi câu có `LIMIT` —
/// ví dụ `compact_via` gọi `list_messages(..., 0)`; nếu PG hiểu 0 là `LIMIT 0` thì
/// compaction luôn thấy lịch sử rỗng và không bao giờ nén (lỗi im lặng, khó truy vết).
pub(crate) fn pg_limit(limit: usize) -> i64 {
    if limit == 0 { i64::MAX } else { limit as i64 }
}

/// Số message mang ảnh **mới nhất** được giữ nguyên payload base64 khi đọc lịch sử
/// qua [`MessageStore::list_messages`](super::traits::MessageStore::list_messages).
/// Ảnh cũ hơn bị thay bằng ghi chú văn bản ([`IMAGE_STRIPPED_NOTE`]).
///
/// # Vì sao phải strip (OOM 2026-12-27)
///
/// Ngân sách context đếm mỗi ảnh cố định 1.600 token dù base64 thật có thể hàng
/// chục MB — một phiên nhiều screenshot có thể mang hàng trăm MB vào RAM **mỗi
/// bước** dựng context, nhân với số subagent chạy song song và số bản copy khi
/// serialize request ⇒ 13,5GB RSS, kernel OOM-killer giết Bean. Trần này biến
/// chi phí RAM của ảnh cũ thành hằng số. Nguồn đọc lịch sử (`list_messages`)
/// chỉ phục vụ context builder + compaction — cả hai không cần lại base64 của
/// ảnh cũ; REST đọc nguyên vẹn qua `list_message_records`.
pub(crate) const KEEP_IMAGE_MESSAGES: usize = 2;

/// Ghi chú văn bản thay cho payload ảnh đã lược.
pub(crate) const IMAGE_STRIPPED_NOTE: &str = "[ảnh cũ đã lược khỏi ngữ cảnh để tiết kiệm bộ nhớ]";

/// Thay payload base64 của một message bằng ghi chú văn bản (giữ cấu trúc cặp
/// `assistant(tool_calls)`/`tool` nguyên vẹn — chỉ nội dung đổi).
pub(crate) fn strip_stale_image(message: &mut Message) {
    if message.image.take().is_some() {
        let mut text = message.text.take().unwrap_or_default();
        if !text.trim().is_empty() {
            text.push('\n');
        }
        text.push_str(IMAGE_STRIPPED_NOTE);
        message.text = Some(text);
    }
}

/// Dựng danh sách `StoredMessage` (cũ → mới) cho `MemoryStore::list_messages`:
/// gán `seq` theo vị trí trong phiên và strip payload ảnh cũ — chỉ giữ
/// [`KEEP_IMAGE_MESSAGES`] ảnh mới nhất **của toàn phiên** (khớp đúng quy tắc
/// SQL của `PostgresStore`, test parity bắt được hành vi lệch — OOM 2026-12-27).
pub(crate) fn stored_messages_with_stale_images_stripped(
    messages: &[Message],
    start: usize,
    upper: usize,
) -> Vec<super::types::StoredMessage> {
    let keep_image_seqs: std::collections::HashSet<u64> = messages
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, message)| message.image.is_some())
        .take(KEEP_IMAGE_MESSAGES)
        .map(|(index, _)| index as u64 + 1)
        .collect();
    messages[start..upper]
        .iter()
        .enumerate()
        .map(|(offset, message)| {
            let seq = (start + offset) as u64 + 1;
            let mut message = message.clone();
            if !keep_image_seqs.contains(&seq) {
                strip_stale_image(&mut message);
            }
            super::types::StoredMessage { seq, message }
        })
        .collect()
}

/// Ước lượng token theo `chars / 4` khi provider không có API đếm (agents.md mục 8.2).
pub(crate) fn estimate_tokens(messages: &[Message]) -> u64 {
    let chars: u64 = messages
        .iter()
        .map(|msg| msg.text_for_search().chars().count() as u64)
        .sum();
    chars / CHARS_PER_TOKEN
}

/// Chuyển lịch sử thành transcript cho prompt tóm tắt (kèm hành động tool).
pub(crate) fn render_transcript(messages: &[Message]) -> String {
    let mut out = String::new();
    for msg in messages {
        out.push_str(msg.role.as_str());
        out.push_str(": ");
        if let Some(text) = &msg.text {
            out.push_str(text);
        }
        for call in &msg.tool_calls {
            out.push_str(&format!("\n  [gọi {}] {}", call.name, call.args));
        }
        if msg.is_error {
            out.push_str("\n  (lỗi)");
        }
        out.push('\n');
    }
    out
}

/// Mốc thời gian hiện tại ở định dạng RFC3339 UTC (micro giây).
///
/// Ở đây chứ không phải trong `postgres/` vì **cả hai** bản cài đặt đều dùng, và cả hai
/// phải ghi cùng một định dạng — nếu mỗi bản tự định nghĩa, một bản sẽ ghi timestamp
/// lệch định dạng và so sánh chuỗi trong SQL (`>` cho `next_attempt_at`) sẽ hỏng.
pub(crate) fn now_rfc3339() -> String {
    bean_types::time::now_rfc3339()
}
