//! Truy vấn Bean World nhóm **note** (`work_notes`) — mirror
//! `sqlite/q_bw_note.rs`. Hàm tự do nhận `&DbPool` để trait impl ở
//! `q_bw.rs` delegation mỏng sang đây.

use super::q_bw::{id_to_sql, note_from_row, row_u64};
use crate::store::shared::now_rfc3339;
use crate::store::{NewWorkNote, StoreError, WORK_NOTES_MAX_CHARS, WorkNote};

/// Thêm ghi chú cho task — mirror sqlite `add_work_note`.
pub(super) async fn add_work_note(
    pool: &bean_db::DbPool,
    note: NewWorkNote,
) -> Result<WorkNote, StoreError> {
    let text = note.text.trim();
    if text.is_empty() || text.chars().count() > WORK_NOTES_MAX_CHARS {
        return Err(StoreError::Internal(format!(
            "ghi chú phải 1..={WORK_NOTES_MAX_CHARS} ký tự"
        )));
    }
    let task_id_i64 = id_to_sql(note.task_id)?;
    let task_exists = sqlx::query("SELECT id FROM work_tasks WHERE id = $1")
        .bind(task_id_i64)
        .fetch_optional(pool)
        .await?;
    if task_exists.is_none() {
        return Err(StoreError::Internal(format!(
            "task id={} không tồn tại",
            note.task_id
        )));
    }
    let now = now_rfc3339();
    let row = sqlx::query(
        "INSERT INTO work_notes (task_id, author, text, created_at) \
         VALUES ($1, $2, $3, $4) \
         RETURNING id",
    )
    .bind(task_id_i64)
    .bind(&note.author)
    .bind(text)
    .bind(&now)
    .fetch_one(pool)
    .await
    .map_err(|err| StoreError::Internal(format!("thêm ghi chú thất bại: {err}")))?;
    // Task có hoạt động mới: đẩy updated_at để board xếp lại theo sửa đổi (khớp sqlite).
    sqlx::query("UPDATE work_tasks SET updated_at = $1 WHERE id = $2")
        .bind(&now)
        .bind(task_id_i64)
        .execute(pool)
        .await?;
    Ok(WorkNote {
        id: row_u64(&row, "id")?,
        task_id: note.task_id,
        author: note.author,
        text: text.to_string(),
        created_at: now,
    })
}

/// Liệt kê ghi chú của task theo thứ tự thời gian — mirror sqlite `list_work_notes`.
pub(super) async fn list_work_notes(
    pool: &bean_db::DbPool,
    task_id: u64,
) -> Result<Vec<WorkNote>, StoreError> {
    let task_id_i64 = id_to_sql(task_id)?;
    let rows = sqlx::query(
        "SELECT id, task_id, author, text, created_at FROM work_notes \
         WHERE task_id = $1 ORDER BY id ASC",
    )
    .bind(task_id_i64)
    .fetch_all(pool)
    .await?;
    rows.iter().map(note_from_row).collect()
}
