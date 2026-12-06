//! Allowlist tool theo project (D32) — bảng `project_tool_allows`. Mirror của
//! sqlite/q_tool.rs (phần project allow).

use async_trait::async_trait;
use sqlx::Row;

use super::PostgresStore;
use crate::store::StoreError;
use crate::store::shared::now_rfc3339;
use crate::traits::traits::*;

#[async_trait]
impl ProjectAllowStore for PostgresStore {
    /// Cho phép tool cho cả project — UPSERT theo khoá (project, tool);
    /// cho phép lại chỉ làm mới metadata.
    async fn allow_tool_for_project(
        &self,
        project: &str,
        tool: &str,
        created_by: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO project_tool_allows (project, tool, created_at, created_by) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (project, tool) DO UPDATE SET \
               created_at = EXCLUDED.created_at, created_by = EXCLUDED.created_by",
        )
        .bind(project)
        .bind(tool)
        .bind(now_rfc3339())
        .bind(created_by)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Tool đã được allowlist cho project?
    async fn project_tool_allowed(&self, project: &str, tool: &str) -> Result<bool, StoreError> {
        // Literal 1 trên PG là int4 — cast bigint để khớp kiểu decode (i64,).
        let row: Option<(i64,)> = sqlx::query_as(
            "SELECT 1::bigint FROM project_tool_allows WHERE project = $1 AND tool = $2",
        )
        .bind(project)
        .bind(tool)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.is_some())
    }

    /// Mọi allow đang hiệu lực (sort theo project, tool) — màn quản lý UI.
    async fn project_tool_allows(&self) -> Result<Vec<ProjectToolAllow>, StoreError> {
        let rows = sqlx::query(
            "SELECT project, tool, created_at, created_by FROM project_tool_allows \
             ORDER BY project, tool",
        )
        .map(|row: sqlx::postgres::PgRow| {
            Ok(ProjectToolAllow {
                project: row.get("project"),
                tool: row.get("tool"),
                created_at: row.get("created_at"),
                created_by: row.get("created_by"),
            })
        })
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().collect()
    }

    /// Thu hồi allow; `false` khi cặp (project, tool) không tồn tại.
    async fn revoke_project_tool_allow(
        &self,
        project: &str,
        tool: &str,
    ) -> Result<bool, StoreError> {
        let result =
            sqlx::query("DELETE FROM project_tool_allows WHERE project = $1 AND tool = $2")
                .bind(project)
                .bind(tool)
                .execute(&self.pool)
                .await?;
        Ok(result.rows_affected() > 0)
    }
}
