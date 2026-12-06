//! Bean world: projects/tasks/notes — bảng điều khiển công việc dùng chung giữa
//! người thật và agent. Mirror ngữ nghĩa của `sqlite/q_bw_project.rs`,
//! `sqlite/q_bw_task.rs` và `sqlite/q_bw_note.rs`; hằng trần ký tự + validator nằm
//! ở `crate::store` (một nguồn chân lý dùng chung cả hai bản cài đặt, không nhân bản
//! luật validate). Khác sqlite (rusqlite blocking + worker), sqlx là async nên file
//! này cài thẳng trait `WorkStore` — không cần lớp `command`/`worker`.

use async_trait::async_trait;
use sqlx::Row;
use sqlx::postgres::PgRow;

use super::PostgresStore;
use crate::store::shared::now_rfc3339;
use crate::store::{
    NewWorkNote, NewWorkProject, NewWorkTask, StoreError, WORK_NOTES_MAX_CHARS,
    WORK_PROJECT_NAME_MAX_CHARS, WORK_TASK_PRIORITIES, WORK_TASK_STATUSES,
    WORK_TASK_TITLE_MAX_CHARS, WorkNote, WorkProject, WorkTask, WorkTaskFilter, WorkTaskUpdate,
    validate_work_priority, validate_work_status,
};
use crate::traits::traits::*;

// ---------------------------------------------------------------------------
// Helper dùng chung: chuyển đổi ID, validate, đọc hàng
// ---------------------------------------------------------------------------

/// ID của trait là `u64`, khoá chính PG là BIGSERIAL (`i64`) — chặn tràn khi bind.
fn id_to_sql(id: u64) -> Result<i64, StoreError> {
    i64::try_from(id).map_err(|_| StoreError::Internal("id vượt giới hạn PostgreSQL".into()))
}

/// Đọc cột BIGINT thành `u64` (`u64::try_from`; âm là dữ liệu hỏng → lỗi, không panic).
fn row_u64(row: &PgRow, column: &str) -> Result<u64, StoreError> {
    let raw: i64 = row.get(column);
    u64::try_from(raw).map_err(|_| StoreError::Internal(format!("cột `{column}` âm")))
}

/// Kiểm tra giá trị trạng thái trước khi ghi — thông báo khớp sqlite/q_bw.rs
/// (contract test khớp chuỗi lỗi giữa hai bản cài đặt).
fn validate_status(status: &str) -> Result<(), StoreError> {
    if validate_work_status(status) {
        return Ok(());
    }
    Err(StoreError::Internal(format!(
        "trạng thái `{status}` không hợp lệ — chỉ nhận: {}",
        WORK_TASK_STATUSES.join(", ")
    )))
}

/// Kiểm tra giá trị priority trước khi ghi — thông báo khớp sqlite/q_bw.rs.
fn validate_priority(priority: &str) -> Result<(), StoreError> {
    if validate_work_priority(priority) {
        return Ok(());
    }
    Err(StoreError::Internal(format!(
        "priority `{priority}` không hợp lệ — chỉ nhận: {}",
        WORK_TASK_PRIORITIES.join(", ")
    )))
}

fn project_from_row(row: &PgRow) -> Result<WorkProject, StoreError> {
    Ok(WorkProject {
        id: row_u64(row, "id")?,
        name: row.get("name"),
        description: row.get("description"),
        status: row.get("status"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    })
}

fn task_from_row(row: &PgRow) -> Result<WorkTask, StoreError> {
    Ok(WorkTask {
        id: row_u64(row, "id")?,
        project_id: row_u64(row, "project_id")?,
        title: row.get("title"),
        notes: row.get("notes"),
        status: row.get("status"),
        priority: row.get("priority"),
        assignee: row.get("assignee"),
        created_by: row.get("created_by"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
        done_at: row.get("done_at"),
    })
}

fn note_from_row(row: &PgRow) -> Result<WorkNote, StoreError> {
    Ok(WorkNote {
        id: row_u64(row, "id")?,
        task_id: row_u64(row, "task_id")?,
        author: row.get("author"),
        text: row.get("text"),
        created_at: row.get("created_at"),
    })
}

#[async_trait]
impl WorkStore for PostgresStore {
    async fn list_projects(&self) -> Result<Vec<WorkProject>, StoreError> {
        let rows = sqlx::query(
            "SELECT id, name, description, status, created_at, updated_at \
             FROM work_projects ORDER BY id DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(project_from_row).collect()
    }

    async fn create_project(&self, project: NewWorkProject) -> Result<WorkProject, StoreError> {
        let name = project.name.trim();
        if name.is_empty() || name.chars().count() > WORK_PROJECT_NAME_MAX_CHARS {
            return Err(StoreError::Internal(format!(
                "tên project phải 1..={WORK_PROJECT_NAME_MAX_CHARS} ký tự"
            )));
        }
        if project.description.chars().count() > WORK_NOTES_MAX_CHARS {
            return Err(StoreError::Internal(format!(
                "mô tả project tối đa {WORK_NOTES_MAX_CHARS} ký tự"
            )));
        }
        let now = now_rfc3339();
        let row = sqlx::query(
            "INSERT INTO work_projects (name, description, status, created_at, updated_at) \
             VALUES ($1, $2, 'active', $3, $3) \
             RETURNING id",
        )
        .bind(name)
        .bind(project.description.trim())
        .bind(&now)
        .fetch_one(&self.pool)
        .await
        // UNIQUE(name) của PG chặn trùng — đổi lỗi thô thành câu đọc được (khớp sqlite).
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                StoreError::Internal(format!("project `{name}` đã tồn tại"))
            }
            _ => StoreError::Internal(format!("tạo project thất bại: {err}")),
        })?;
        Ok(WorkProject {
            id: row_u64(&row, "id")?,
            name: name.to_string(),
            description: project.description.trim().to_string(),
            status: "active".into(),
            created_at: now.clone(),
            updated_at: now,
        })
    }

    async fn set_project_status(
        &self,
        id: u64,
        status: &str,
    ) -> Result<Option<WorkProject>, StoreError> {
        if status != "active" && status != "archived" {
            return Err(StoreError::Internal(
                "trạng thái project chỉ nhận: active, archived".into(),
            ));
        }
        let id_i64 = id_to_sql(id)?;
        let now = now_rfc3339();
        let changed =
            sqlx::query("UPDATE work_projects SET status = $1, updated_at = $2 WHERE id = $3")
                .bind(status)
                .bind(&now)
                .bind(id_i64)
                .execute(&self.pool)
                .await?
                .rows_affected();
        if changed == 0 {
            return Ok(None);
        }
        let row = sqlx::query(
            "SELECT id, name, description, status, created_at, updated_at \
             FROM work_projects WHERE id = $1",
        )
        .bind(id_i64)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|row| project_from_row(&row)).transpose()
    }

    async fn list_work_tasks(&self, filter: WorkTaskFilter) -> Result<Vec<WorkTask>, StoreError> {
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
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(task_from_row).collect()
    }

    async fn create_work_task(&self, task: NewWorkTask) -> Result<WorkTask, StoreError> {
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
            .fetch_optional(&self.pool)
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
        .fetch_one(&self.pool)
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

    async fn update_work_task(
        &self,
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
            .fetch_optional(&self.pool)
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
        .execute(&self.pool)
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
        .fetch_optional(&self.pool)
        .await?;
        row.map(|row| task_from_row(&row)).transpose()
    }

    async fn delete_work_task(&self, id: u64) -> Result<bool, StoreError> {
        let id_i64 = id_to_sql(id)?;
        // Ghi chú cascade theo FK `ON DELETE CASCADE` (khớp sqlite).
        let changed = sqlx::query("DELETE FROM work_tasks WHERE id = $1")
            .bind(id_i64)
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok(changed > 0)
    }

    async fn add_work_note(&self, note: NewWorkNote) -> Result<WorkNote, StoreError> {
        let text = note.text.trim();
        if text.is_empty() || text.chars().count() > WORK_NOTES_MAX_CHARS {
            return Err(StoreError::Internal(format!(
                "ghi chú phải 1..={WORK_NOTES_MAX_CHARS} ký tự"
            )));
        }
        let task_id_i64 = id_to_sql(note.task_id)?;
        let task_exists = sqlx::query("SELECT id FROM work_tasks WHERE id = $1")
            .bind(task_id_i64)
            .fetch_optional(&self.pool)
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
        .fetch_one(&self.pool)
        .await
        .map_err(|err| StoreError::Internal(format!("thêm ghi chú thất bại: {err}")))?;
        // Task có hoạt động mới: đẩy updated_at để board xếp lại theo sửa đổi (khớp sqlite).
        sqlx::query("UPDATE work_tasks SET updated_at = $1 WHERE id = $2")
            .bind(&now)
            .bind(task_id_i64)
            .execute(&self.pool)
            .await?;
        Ok(WorkNote {
            id: row_u64(&row, "id")?,
            task_id: note.task_id,
            author: note.author,
            text: text.to_string(),
            created_at: now,
        })
    }

    async fn list_work_notes(&self, task_id: u64) -> Result<Vec<WorkNote>, StoreError> {
        let task_id_i64 = id_to_sql(task_id)?;
        let rows = sqlx::query(
            "SELECT id, task_id, author, text, created_at FROM work_notes \
             WHERE task_id = $1 ORDER BY id ASC",
        )
        .bind(task_id_i64)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(note_from_row).collect()
    }

    async fn open_work_tasks(&self, limit: usize) -> Result<Vec<WorkTask>, StoreError> {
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
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(task_from_row).collect()
    }
}
