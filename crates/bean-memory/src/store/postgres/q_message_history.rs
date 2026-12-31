//! SQL cho `list_messages` — lịch sử phục vụ **model** (context builder +
//! compaction), có strip payload ảnh cũ (OOM 2026-12-27). Tách khỏi
//! `q_message.rs` vì đây là truy vấn đọc **nhiều** hàng nhất hệ thống
//! (compaction đọc cả phiên) và phần SQL dài; thân hàm vẫn nằm trong impl
//! `MessageStore` của `q_message.rs` (trait impl không tách được nhiều block).
//! REST đọc nguyên vẹn qua `list_message_records` (cũng ở `q_message.rs`).

/// `list_messages` có phân trang (`before_seq`) — ảnh cũ bị strip payload,
/// chỉ giữ `KEEP_IMAGE_MESSAGES` ảnh mới nhất của phiên (xem doc trait).
pub(super) const SQL_STRIP_BEFORE: &str = r#"SELECT seq, role,
   CASE WHEN content_json ? 'image' AND seq NOT IN (
            SELECT seq FROM messages
            WHERE session_id = $1 AND content_json ? 'image'
            ORDER BY seq DESC LIMIT $4)
        THEN jsonb_set(content_json - 'image', '{text}',
             to_jsonb(coalesce(content_json->>'text', '') || '[ảnh cũ đã lược khỏi ngữ cảnh để tiết kiệm bộ nhớ]'))
        ELSE content_json END AS content_json,
   created_at
   FROM messages
   WHERE session_id = $1 AND seq < $2
   ORDER BY seq DESC
   LIMIT $3"#;

/// `list_messages` toàn phiên (`limit = 0`, compaction dùng) — cùng quy tắc strip.
pub(super) const SQL_STRIP_ALL: &str = r#"SELECT seq, role,
   CASE WHEN content_json ? 'image' AND seq NOT IN (
            SELECT seq FROM messages
            WHERE session_id = $1 AND content_json ? 'image'
            ORDER BY seq DESC LIMIT $3)
        THEN jsonb_set(content_json - 'image', '{text}',
             to_jsonb(coalesce(content_json->>'text', '') || '[ảnh cũ đã lược khỏi ngữ cảnh để tiết kiệm bộ nhớ]'))
        ELSE content_json END AS content_json,
   created_at
   FROM messages
   WHERE session_id = $1
   ORDER BY seq DESC
   LIMIT $2"#;

/// Chặn lệch giữa ghi chú nhúng trong SQL literal và const dùng bởi `MemoryStore`:
/// hai bản cài đặt phải trả đúng cùng một text cho ảnh đã strip (test parity).
#[test]
fn strip_queries_preserve_image_note() {
    assert!(SQL_STRIP_BEFORE.contains(crate::store::shared::IMAGE_STRIPPED_NOTE));
    assert!(SQL_STRIP_ALL.contains(crate::store::shared::IMAGE_STRIPPED_NOTE));
}
