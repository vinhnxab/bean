//! Khôi phục run bị ngắt cho PostgreSQL. Chạy **một lần lúc boot** trong `open_store`,
//! trước khi Router nhận run mới nên không có tranh chấp writer.
//!
//! Vì sao chỉ vá đuôi phiên: `append` ghi DB đồng bộ theo thứ tự phát sinh, nên một
//! crash chỉ có thể cắt phần cuối. Không bao giờ tồn tại hai `assistant` dang dở phân
//! tán trong một phiên — nếu có, đó là dữ liệu hỏng vì lý do khác và phải để nguyên
//! để điều tra, không "vá mù".

use bean_types::Message;
use sqlx::Row;

use crate::store::shared::now_rfc3339;
use crate::store::types::StoreError;

/// Nội dung tool result tổng hợp cho `tool_call` chưa kịp trả lời khi tiến trình chết
/// (cùng nội dung mà rule "huỷ giữa chừng ghi result tổng hợp" dùng — mục 6).
const INTERRUPTED_NOTE: &str =
    "[bị ngắt giữa chừng: Bean vừa khởi động lại trong lúc tool đang chạy]";

/// Quét toàn bộ phiên trong DB, chèn tool result tổng hợp cho đuôi dang dở.
///
/// Trả về số message đã chèn. Mỗi phiên vá trong transaction riêng: một phiên hỏng
/// (JSON không parse được) không cản các phiên khác — log warn và đi tiếp.
///
/// # Errors
/// [`StoreError::Internal`] khi truy vấn hay ghi thất bại.
pub async fn repair_interrupted_runs(pool: &bean_db::DbPool) -> Result<usize, StoreError> {
    let session_ids: Vec<i64> = sqlx::query("SELECT id FROM sessions")
        .fetch_all(pool)
        .await?
        .iter()
        .map(|row| row.get::<i64, _>("id"))
        .collect();
    let mut repaired = 0usize;
    for session_id in session_ids {
        match repair_session_tail(pool, session_id).await {
            Ok(count) => repaired += count,
            Err(error) => {
                tracing::warn!(session_id, error = %error, "Skipping failed session tail repair");
            }
        }
    }
    Ok(repaired)
}

/// Sửa đuôi một phiên: trả về số tool result tổng hợp đã chèn.
async fn repair_session_tail(pool: &bean_db::DbPool, session_id: i64) -> Result<usize, StoreError> {
    let mut tx = pool.begin().await?;
    // Đi ngược từ cuối: gom tool_call_id đã được trả lời trong **khối tool trailing**,
    // dừng ở dòng không phải `tool` đầu tiên — ứng viên `assistant` dang dở (hoặc
    // `user`/`assistant` thường ⇒ phiên sạch). JSON hỏng ở dòng history cũ coi như
    // "không mang tool_call_id" để không làm sập cả lần boot vì dữ liệu rác.
    let rows = sqlx::query(
        "SELECT seq, role, content_json FROM messages \
         WHERE session_id = $1 ORDER BY seq DESC",
    )
    .bind(session_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut answered: Vec<String> = Vec::new();
    let mut dangling: Option<Vec<bean_types::ToolCall>> = None;
    for row in &rows {
        let role: String = row.get("role");
        if role == "tool" {
            let content: serde_json::Value = row.get("content_json");
            if let Ok(message) = serde_json::from_value::<Message>(content)
                && let Some(id) = message.tool_call_id
            {
                answered.push(id);
            }
            continue;
        }
        if role == "assistant" {
            let content: serde_json::Value = row.get("content_json");
            if let Ok(message) = serde_json::from_value::<Message>(content)
                && !message.tool_calls.is_empty()
            {
                dangling = Some(message.tool_calls);
            }
        }
        break;
    }
    let Some(calls) = dangling else {
        // Phiên sạch: transaction chỉ đọc — commit để nhả connection.
        tx.commit().await?;
        return Ok(0);
    };
    let missing: Vec<&bean_types::ToolCall> = calls
        .iter()
        .filter(|call| !answered.contains(&call.id))
        .collect();
    if missing.is_empty() {
        tx.commit().await?;
        return Ok(0);
    }

    let now = now_rfc3339();
    let mut inserted = 0usize;
    for call in missing {
        let next_seq: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM messages WHERE session_id = $1",
        )
        .bind(session_id)
        .fetch_one(&mut *tx)
        .await?;
        let mut message = Message::tool(call.id.clone(), INTERRUPTED_NOTE);
        message.is_error = true;
        let content_json = serde_json::to_value(&message)
            .map_err(|error| StoreError::Internal(format!("serialize message: {error}")))?;
        sqlx::query(
            "INSERT INTO messages (session_id, seq, role, content_json, text_for_search, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(session_id)
        .bind(next_seq)
        .bind("tool")
        .bind(content_json)
        .bind(INTERRUPTED_NOTE)
        .bind(&now)
        .execute(&mut *tx)
        .await?;
        inserted += 1;
    }
    tx.commit().await?;
    Ok(inserted)
}
