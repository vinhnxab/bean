//! Truy vấn Bean World nhóm **task** (`work_tasks`) — mirror
//! `sqlite/q_bw_task.rs`. Hàm tự do nhận `&DbPool` để trait impl ở
//! `q_bw.rs` delegation mỏng sang đây.

use super::q_bw::{id_to_sql, row_u64, task_from_row};
use crate::store::shared::now_rfc3339;
use crate::store::{
    NewWorkTask, StoreError, WORK_NOTES_MAX_CHARS, WORK_TASK_PRIORITIES, WORK_TASK_STATUSES,
    WORK_TASK_TITLE_MAX_CHARS, WorkTask, WorkTaskFilter, WorkTaskUpdate, validate_work_priority,
    validate_work_status,
};

/// Kiểm tra giá trị trạng thái trước khi ghi — thông báo khớp sqlite/q_bw.rs
/// (contract test khớp chuỗi lỗi giữa hai bản cài đặt).
pub(super) fn validate_status(status: &str) -> Result<(), StoreError> {
    if validate_work_status(status) {
        return Ok(());
    }
    Err(StoreError::Internal(format!(
        "trạng thái `{status}` không hợp lệ — chỉ nhận: {}",
        WORK_TASK_STATUSES.join(", ")
    )))
}

/// Kiểm tra giá trị priority trước khi ghi — thông báo khớp sqlite/q_bw.rs.
pub(super) fn validate_priority(priority: &str) -> Result<(), StoreError> {
    if validate_work_priority(priority) {
        return Ok(());
    }
    Err(StoreError::Internal(format!(
        "priority `{priority}` không hợp lệ — chỉ nhận: {}",
        WORK_TASK_PRIORITIES.join(", ")
    )))
}

/// Liệt kê task theo bộ lọc (project/status/assignee) — mirror sqlite `list_work_tasks`.
pub(super) async fn list_work_tasks(
    pool: &bean_db::DbPool,
    filter: WorkTaskFilter,
) -> Result<Vec<WorkTask>, StoreError> {
    // Validate trước khi chạm SQL (khớp sqlite: lỗi tham số không đổi dữ liệu).
    if let Some(status) = &filter.status {
        validate_status(status)?;
    }
    // Mỗi bộ lọc một placeholder cố định; `NULL` nghĩa là "không lọc" — mọi giá
    // trị đều qua tham số, chỉ tên cột cố định nằm trong SQL (an toàn injection).
    let rows = sqlx::query(
        "SELECT id, project_id, title, notes, status, priority, assignee, created_by, \
                created_at, updated_at, done_at \
         FROM work_tasks \
         WHERE ($1::BIGINT IS NULL OR project_id = $1) \
           AND ($2::TEXT IS NULL OR status = $2) \
           AND ($3::TEXT IS NULL OR assignee = $3) \
         ORDER BY id DESC",
    )
    .bind(filter.project_id.map(id_to_sql).transpose()?)
    .bind(filter.status.clone())
    .bind(filter.assignee.clone())
    .fetch_all(pool)
    .await?;
    rows.iter().map(task_from_row).collect()
}

/// Tạo task mới (`status = 'open'`) — mirror sqlite `create_work_task`.
pub(super) async fn create_work_task(
    pool: &bean_db::DbPool,
    task: NewWorkTask,
) -> Result<WorkTask, StoreError> {
    let title = task.title.trim();
    if title.is_empty() || title.chars().count() > WORK_TASK_TITLE_MAX_CHARS {
        return Err(StoreError::Internal(format!(
            "tiêu đề task phải 1..={WORK_TASK_TITLE_MAX_CHARS} ký tự"
        )));
    }
    if task.notes.chars().count() > WORK_NOTES_MAX_CHARS {
        return Err(StoreError::Internal(format!(
            "notes tối đa {WORK_NOTES_MAX_CHARS} ký tự"
        )));
    }
    validate_priority(&task.priority)?;
    let project_id_i64 = id_to_sql(task.project_id)?;
    // FK của PG chặn project không tồn tại, nhưng đổi lỗi thô thành câu đọc được
    // để model tự sửa (project_id sai là lỗi tham số, không phải lỗi hệ thống).
    let project_exists = sqlx::query("SELECT id FROM work_projects WHERE id = $1")
        .bind(project_id_i64)
        .fetch_optional(pool)
        .await?;
    if project_exists.is_none() {
        return Err(StoreError::Internal(format!(
            "project id={} không tồn tại — hãy `project_list` trước khi thêm task",
            task.project_id
        )));
    }
    let now = now_rfc3339();
    let row = sqlx::query(
        "INSERT INTO work_tasks \
           (project_id, title, notes, status, priority, assignee, created_by, created_at, updated_at) \
         VALUES ($1, $2, $3, 'open', $4, $5, $6, $7, $7) \
         RETURNING id",
    )
    .bind(project_id_i64)
    .bind(title)
    .bind(task.notes.trim())
    .bind(&task.priority)
    .bind(task.assignee.trim())
    .bind(&task.created_by)
    .bind(&now)
    .fetch_one(pool)
    .await
    .map_err(|err| StoreError::Internal(format!("tạo task thất bại: {err}")))?;
    Ok(WorkTask {
        id: row_u64(&row, "id")?,
        project_id: task.project_id,
        title: title.to_string(),
        notes: task.notes.trim().to_string(),
        status: "open".into(),
        priority: task.priority,
        assignee: task.assignee.trim().to_string(),
        created_by: task.created_by,
        created_at: now.clone(),
        updated_at: now,
        done_at: None,
    })
}

/// Cập nhật từng phần một task — mirror sqlite `update_work_task`.
pub(super) async fn update_work_task(
    pool: &bean_db::DbPool,
    id: u64,
    update: WorkTaskUpdate,
) -> Result<Option<WorkTask>, StoreError> {
    let id_i64 = id_to_sql(id)?;
    // Validate từng trường trước khi chạm SQL (khớp sqlite: lỗi tham số không
    // đổi dữ liệu). Giá trị thật được bind trong UPDATE tĩnh bên dưới.
    if let Some(title) = &update.title {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > WORK_TASK_TITLE_MAX_CHARS {
            return Err(StoreError::Internal(format!(
                "tiêu đề task phải 1..={WORK_TASK_TITLE_MAX_CHARS} ký tự"
            )));
        }
    }
    if let Some(notes) = &update.notes
        && notes.chars().count() > WORK_NOTES_MAX_CHARS
    {
        return Err(StoreError::Internal(format!(
            "notes tối đa {WORK_NOTES_MAX_CHARS} ký tự"
        )));
    }
    if let Some(status) = &update.status {
        validate_status(status)?;
    }
    if let Some(priority) = &update.priority {
        validate_priority(priority)?;
    }
    // Cập nhật rỗng = không đổi gì: trả lại bản ghi hiện tại (khớp sqlite —
    // không bump updated_at cho lượt gọi vô nội dung).
    if update.title.is_none()
        && update.notes.is_none()
        && update.status.is_none()
        && update.priority.is_none()
        && update.assignee.is_none()
    {
        // Không có gì đổi: vẫn trả bản ghi hiện tại để caller khỏi truy vấn lại.
        let row = sqlx::query(
            "SELECT id, project_id, title, notes, status, priority, assignee, \
             created_by, created_at, updated_at, done_at \
             FROM work_tasks WHERE id = $1",
        )
        .bind(id_i64)
        .fetch_optional(pool)
        .await?;
        return row.map(|row| task_from_row(&row)).transpose();
    }
    let now = now_rfc3339();
    // UPDATE tĩnh duy nhất — sqlx 0.9 từ chối SQL động lúc compile (`SqlSafeStr`):
    // trường không có mặt giữ nguyên giá trị qua COALESCE; `done_at` theo đúng
    // ngữ nghĩa sqlite: status="done" đóng dấu thời điểm, rời "done" xoá dấu,
    // không đụng status thì giữ nguyên.
    let changed = sqlx::query(
        "UPDATE work_tasks SET \
           title = COALESCE($2::TEXT, title), \
           notes = COALESCE($3::TEXT, notes), \
           status = COALESCE($4::TEXT, status), \
           priority = COALESCE($5::TEXT, priority), \
           assignee = COALESCE($6::TEXT, assignee), \
           done_at = CASE \
               WHEN $4::TEXT IS NULL THEN done_at \
               WHEN $4::TEXT = 'done' THEN $7::TEXT \
               ELSE NULL \
           END, \
           updated_at = $7::TEXT \
         WHERE id = $1",
    )
    .bind(id_i64)
    .bind(update.title.as_deref().map(str::trim))
    .bind(update.notes.as_deref().map(str::trim))
    .bind(update.status.as_deref())
    .bind(update.priority.as_deref())
    .bind(update.assignee.as_deref().map(str::trim))
    .bind(&now)
    .execute(pool)
    .await?
    .rows_affected();
    if changed == 0 {
        return Ok(None);
    }
    let row = sqlx::query(
        "SELECT id, project_id, title, notes, status, priority, assignee, \
         created_by, created_at, updated_at, done_at \
         FROM work_tasks WHERE id = $1",
    )
    .bind(id_i64)
    .fetch_optional(pool)
    .await?;
    row.map(|row| task_from_row(&row)).transpose()
}

/// Xoá task (note cascade theo FK `ON DELETE CASCADE`) — mirror sqlite `delete_work_task`.
pub(super) async fn delete_work_task(pool: &bean_db::DbPool, id: u64) -> Result<bool, StoreError> {
    let id_i64 = id_to_sql(id)?;
    let changed = sqlx::query("DELETE FROM work_tasks WHERE id = $1")
        .bind(id_i64)
        .execute(pool)
        .await?
        .rows_affected();
    Ok(changed > 0)
}

/// Danh sách task mở, ưu tiên priority rồi mới nhất — mirror sqlite `open_work_tasks`.
pub(super) async fn open_work_tasks(
    pool: &bean_db::DbPool,
    limit: usize,
) -> Result<Vec<WorkTask>, StoreError> {
    let limit = limit.clamp(1, 50) as i64;
    // Ưu tiên priority (urgent cao nhất) rồi việc mới hơn; `done` bị loại.
    let rows = sqlx::query(
        "SELECT id, project_id, title, notes, status, priority, assignee, created_by, \
                created_at, updated_at, done_at \
         FROM work_tasks \
         WHERE status IN ('open', 'in_progress', 'blocked') \
         ORDER BY CASE priority \
             WHEN 'urgent' THEN 0 \
             WHEN 'high' THEN 1 \
             WHEN 'normal' THEN 2 \
             ELSE 3 \
         END, created_at DESC, id DESC \
         LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    rows.iter().map(task_from_row).collect()
}
