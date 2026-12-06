//! Override bật/tắt tool (`tool_overrides`) — hàng tồn tại = override 2 chiều.
//! Mirror của sqlite/q_tool.rs.

use async_trait::async_trait;
use sqlx::Row;

use super::PostgresStore;
use crate::store::StoreError;
use crate::store::shared::now_rfc3339;
use crate::traits::traits::*;

#[async_trait]
impl ToolOverrideStore for PostgresStore {
    /// Ghi đè trạng thái tool: `enabled = true` bật, `false` tắt — luôn UPSERT hàng.
    ///
    /// Override là **2 chiều**: cả bật lẫn tắt đều ghi hàng (`enabled` 0/1) — để
    /// thắng được seed từ `[tools].enabled` ở cả hai phía. Idempotent (UPSERT).
    async fn set_tool_enabled(
        &self,
        name: &str,
        enabled: bool,
        updated_by: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO tool_overrides (name, enabled, updated_at, updated_by) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (name) DO UPDATE SET \
               enabled = EXCLUDED.enabled, updated_at = EXCLUDED.updated_at, \
               updated_by = EXCLUDED.updated_by",
        )
        .bind(name)
        // Cột `enabled` là INTEGER (int4) trên PG — bind i32 để không lệch kiểu.
        .bind(i32::from(enabled))
        .bind(now_rfc3339())
        .bind(updated_by)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Mọi override đã lưu (sort theo tên), 2 chiều bật/tắt.
    async fn tool_overrides(&self) -> Result<Vec<ToolOverride>, StoreError> {
        let rows = sqlx::query("SELECT name, enabled FROM tool_overrides ORDER BY name")
            .map(|row: sqlx::postgres::PgRow| {
                Ok(ToolOverride {
                    name: row.get("name"),
                    enabled: row.get::<i32, _>("enabled") != 0,
                })
            })
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter().collect()
    }
}
