//! Truy vấn bật/tắt tool runtime (`tool_overrides`) — hàng tồn tại = override 2 chiều.

use rusqlite::{Connection, params};

use super::migration::internal;
use crate::store::shared::now_rfc3339;
use crate::store::types::StoreError;
use crate::traits::traits::{ProjectToolAllow, ToolOverride};

// ---------------------------------------------------------------------------
// Tool override (runtime toggle từ UI — thắng seed `[tools].enabled`)
// ---------------------------------------------------------------------------

/// Ghi đè trạng thái tool: `enabled = true` bật, `false` tắt — luôn UPSERT hàng.
///
/// Khác v7 (hàng tồn tại = bị tắt): override giờ **2 chiều** nên bật không còn xoá
/// hàng — nếu xoá, tool quay về trạng thái seed và việc "bật từ UI" trên tool bị
/// seed tắt sẽ mất tác dụng.
pub(super) fn set_tool_enabled(
    conn: &Connection,
    name: &str,
    enabled: bool,
    updated_by: &str,
) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO tool_overrides(name, enabled, updated_at, updated_by) \
         VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT(name) DO UPDATE SET enabled = excluded.enabled, \
         updated_at = excluded.updated_at, updated_by = excluded.updated_by",
        params![name, i64::from(enabled), now_rfc3339(), updated_by],
    )
    .map_err(internal)?;
    Ok(())
}

/// Mọi override đã lưu (sort theo tên), 2 chiều bật/tắt.
pub(super) fn tool_overrides(conn: &Connection) -> Result<Vec<ToolOverride>, StoreError> {
    let mut statement = conn
        .prepare("SELECT name, enabled FROM tool_overrides ORDER BY name")
        .map_err(internal)?;
    let rows = statement
        .query_map([], |row| {
            Ok(ToolOverride {
                name: row.get(0)?,
                enabled: row.get::<_, i64>(1)? != 0,
            })
        })
        .map_err(internal)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(internal)?);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Allowlist tool theo project (D32) — quyết định tường minh, bền vững qua phiên.
// ---------------------------------------------------------------------------

/// Cho phép tool cho cả project — UPSERT theo khoá (project, tool).
pub(super) fn allow_tool_for_project(
    conn: &Connection,
    project: &str,
    tool: &str,
    created_by: &str,
) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO project_tool_allows(project, tool, created_at, created_by) \
         VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT(project, tool) DO UPDATE SET \
         created_at = excluded.created_at, created_by = excluded.created_by",
        params![project, tool, now_rfc3339(), created_by],
    )
    .map_err(internal)?;
    Ok(())
}

/// Tool đã được allowlist cho project?
pub(super) fn project_tool_allowed(
    conn: &Connection,
    project: &str,
    tool: &str,
) -> Result<bool, StoreError> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM project_tool_allows WHERE project = ?1 AND tool = ?2",
            params![project, tool],
            |row| row.get(0),
        )
        .map(Some)
        .or_else(|err| match err {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(internal(other)),
        })?;
    Ok(found.is_some())
}

/// Mọi allow đang hiệu lực (sort theo project, tool) — màn quản lý UI.
pub(super) fn project_tool_allows(conn: &Connection) -> Result<Vec<ProjectToolAllow>, StoreError> {
    let mut statement = conn
        .prepare(
            "SELECT project, tool, created_at, created_by FROM project_tool_allows \
             ORDER BY project, tool",
        )
        .map_err(internal)?;
    let rows = statement
        .query_map([], |row| {
            Ok(ProjectToolAllow {
                project: row.get(0)?,
                tool: row.get(1)?,
                created_at: row.get(2)?,
                created_by: row.get(3)?,
            })
        })
        .map_err(internal)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(internal)?);
    }
    Ok(out)
}

/// Thu hồi allow; `false` khi cặp (project, tool) không tồn tại.
pub(super) fn revoke_project_tool_allow(
    conn: &Connection,
    project: &str,
    tool: &str,
) -> Result<bool, StoreError> {
    let affected = conn
        .execute(
            "DELETE FROM project_tool_allows WHERE project = ?1 AND tool = ?2",
            params![project, tool],
        )
        .map_err(internal)?;
    Ok(affected > 0)
}
