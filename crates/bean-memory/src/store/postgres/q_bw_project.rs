//! Truy vấn Bean World nhóm **project** (`work_projects`) — mirror
//! `sqlite/q_bw_project.rs`. Hàm tự do nhận `&DbPool` để trait impl ở
//! `q_bw.rs` delegation mỏng sang đây.

use super::q_bw::{id_to_sql, project_from_row, row_u64};
use crate::store::shared::now_rfc3339;
use crate::store::{
    NewWorkProject, StoreError, WORK_NOTES_MAX_CHARS, WORK_PROJECT_NAME_MAX_CHARS, WorkProject,
};

/// Liệt kê mọi project, mới nhất trước — mirror sqlite `list_projects`.
pub(super) async fn list_projects(pool: &bean_db::DbPool) -> Result<Vec<WorkProject>, StoreError> {
    let rows = sqlx::query(
        "SELECT id, name, description, status, created_at, updated_at \
         FROM work_projects ORDER BY id DESC",
    )
    .fetch_all(pool)
    .await?;
    rows.iter().map(project_from_row).collect()
}

/// Tạo project mới (`status = 'active'`, tên UNIQUE) — mirror sqlite `create_project`.
pub(super) async fn create_project(
    pool: &bean_db::DbPool,
    project: NewWorkProject,
) -> Result<WorkProject, StoreError> {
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
    .fetch_one(pool)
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

/// Đổi trạng thái project (`active`/`archived`) — mirror sqlite `set_project_status`.
pub(super) async fn set_project_status(
    pool: &bean_db::DbPool,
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
            .execute(pool)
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
    .fetch_optional(pool)
    .await?;
    row.map(|row| project_from_row(&row)).transpose()
}
