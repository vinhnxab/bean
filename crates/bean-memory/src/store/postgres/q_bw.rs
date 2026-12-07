//! Lõi chung của Bean World (projects/tasks/notes) — mirror `sqlite/q_bw.rs`:
//! hằng trần ký tự + validator nằm ở `crate::store` (một nguồn chân lý, không
//! nhân bản luật validate), file này giữ helper chuyển đổi hàng và là **facade**
//! điều phối sang các module nhóm nghiệp vụ (`q_bw_project`, `q_bw_task`,
//! `q_bw_note`). Trait impl phải nằm trọn trong một block nên mỗi method ở đây
//! chỉ là delegation mỏng 1-2 dòng gọi hàm tự do nhận `&DbPool` — SQL thật nằm
//! ở file nhóm, trần 300 dòng/query file của test kiến trúc vẫn giữ được.

use async_trait::async_trait;
use sqlx::Row;
use sqlx::postgres::PgRow;

use super::PostgresStore;
use super::q_bw_note;
use super::q_bw_project;
use super::q_bw_task;
use crate::store::StoreError;
use crate::store::types::{WorkNote, WorkProject, WorkTask};
use crate::traits::traits::*;

// ---------------------------------------------------------------------------
// Helper dùng chung: chuyển đổi ID, đọc hàng
// ---------------------------------------------------------------------------

/// ID của trait là `u64`, khoá chính PG là BIGSERIAL (`i64`) — chặn tràn khi bind.
pub(super) fn id_to_sql(id: u64) -> Result<i64, StoreError> {
    i64::try_from(id).map_err(|_| StoreError::Internal("id vượt giới hạn PostgreSQL".into()))
}

/// Đọc cột BIGINT thành `u64` (`u64::try_from`; âm là dữ liệu hỏng → lỗi, không panic).
pub(super) fn row_u64(row: &PgRow, column: &str) -> Result<u64, StoreError> {
    let raw: i64 = row.get(column);
    u64::try_from(raw).map_err(|_| StoreError::Internal(format!("cột `{column}` âm")))
}

/// Ghép một hàng `work_projects` thành `WorkProject`.
pub(super) fn project_from_row(row: &PgRow) -> Result<WorkProject, StoreError> {
    Ok(WorkProject {
        id: row_u64(row, "id")?,
        name: row.get("name"),
        description: row.get("description"),
        status: row.get("status"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    })
}

/// Ghép một hàng `work_tasks` thành `WorkTask`.
pub(super) fn task_from_row(row: &PgRow) -> Result<WorkTask, StoreError> {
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

/// Ghép một hàng `work_notes` thành `WorkNote`.
pub(super) fn note_from_row(row: &PgRow) -> Result<WorkNote, StoreError> {
    Ok(WorkNote {
        id: row_u64(row, "id")?,
        task_id: row_u64(row, "task_id")?,
        author: row.get("author"),
        text: row.get("text"),
        created_at: row.get("created_at"),
    })
}

// ---------------------------------------------------------------------------
// Facade: trait impl điều phối sang các module nhóm nghiệp vụ
// ---------------------------------------------------------------------------

#[async_trait]
impl WorkStore for PostgresStore {
    async fn list_projects(&self) -> Result<Vec<WorkProject>, StoreError> {
        q_bw_project::list_projects(&self.pool).await
    }

    async fn create_project(
        &self,
        project: crate::store::types::NewWorkProject,
    ) -> Result<WorkProject, StoreError> {
        q_bw_project::create_project(&self.pool, project).await
    }

    async fn set_project_status(
        &self,
        id: u64,
        status: &str,
    ) -> Result<Option<WorkProject>, StoreError> {
        q_bw_project::set_project_status(&self.pool, id, status).await
    }

    async fn list_work_tasks(
        &self,
        filter: crate::store::types::WorkTaskFilter,
    ) -> Result<Vec<WorkTask>, StoreError> {
        q_bw_task::list_work_tasks(&self.pool, filter).await
    }

    async fn create_work_task(
        &self,
        task: crate::store::types::NewWorkTask,
    ) -> Result<WorkTask, StoreError> {
        q_bw_task::create_work_task(&self.pool, task).await
    }

    async fn update_work_task(
        &self,
        id: u64,
        update: crate::store::types::WorkTaskUpdate,
    ) -> Result<Option<WorkTask>, StoreError> {
        q_bw_task::update_work_task(&self.pool, id, update).await
    }

    async fn delete_work_task(&self, id: u64) -> Result<bool, StoreError> {
        q_bw_task::delete_work_task(&self.pool, id).await
    }

    async fn add_work_note(
        &self,
        note: crate::store::types::NewWorkNote,
    ) -> Result<WorkNote, StoreError> {
        q_bw_note::add_work_note(&self.pool, note).await
    }

    async fn list_work_notes(&self, task_id: u64) -> Result<Vec<WorkNote>, StoreError> {
        q_bw_note::list_work_notes(&self.pool, task_id).await
    }

    async fn open_work_tasks(&self, limit: usize) -> Result<Vec<WorkTask>, StoreError> {
        q_bw_task::open_work_tasks(&self.pool, limit).await
    }
}

// Ba module nhóm nghiệp vụ được khai báo ở `super` (postgres/mod.rs) làm sibling
// của q_bw — cùng cách tổ chức với sqlite/mod.rs.
