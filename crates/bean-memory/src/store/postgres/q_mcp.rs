//! Token client MCP (M25) — bảng `mcp_clients`, lưu **hash** token, không lưu token.
//! Mirror của sqlite/q_mcp.rs.

use async_trait::async_trait;
use sqlx::Row;

use super::PostgresStore;
use crate::store::{McpClientInfo, StoreError};
use crate::traits::traits::*;

#[async_trait]
impl McpClientStore for PostgresStore {
    async fn create_mcp_client(
        &self,
        token_hash: &str,
        name: &str,
        role: &str,
        created_at: &str,
        expires_at: &str,
    ) -> Result<(), StoreError> {
        // Cấp lại cho cùng tên ⇒ xoá bản ghi cũ trong cùng transaction, nên không
        // bao giờ có hai token cùng lúc cho một client (khớp sqlite/q_mcp.rs).
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM mcp_clients WHERE name = $1")
            .bind(name)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO mcp_clients (token_hash, name, role, created_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(token_hash)
        .bind(name)
        .bind(role)
        .bind(created_at)
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn get_mcp_client(
        &self,
        token_hash: &str,
        now: &str,
    ) -> Result<Option<McpClientInfo>, StoreError> {
        // `expires_at` rỗng ⇒ không hết hạn (giống sqlite).
        sqlx::query(
            "SELECT name, role, created_at, expires_at FROM mcp_clients \
             WHERE token_hash = $1 AND (expires_at = '' OR expires_at > $2)",
        )
        .bind(token_hash)
        .bind(now)
        .map(|row: sqlx::postgres::PgRow| {
            Ok(McpClientInfo {
                name: row.get("name"),
                role: row.get("role"),
                created_at: row.get("created_at"),
                expires_at: row.get("expires_at"),
            })
        })
        .fetch_optional(&self.pool)
        .await?
        .transpose()
    }

    async fn list_mcp_clients(&self) -> Result<Vec<McpClientInfo>, StoreError> {
        let rows = sqlx::query(
            "SELECT name, role, created_at, expires_at FROM mcp_clients ORDER BY created_at, name",
        )
        .map(|row: sqlx::postgres::PgRow| {
            Ok(McpClientInfo {
                name: row.get("name"),
                role: row.get("role"),
                created_at: row.get("created_at"),
                expires_at: row.get("expires_at"),
            })
        })
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().collect()
    }

    async fn delete_mcp_client(&self, name: &str) -> Result<bool, StoreError> {
        let result = sqlx::query("DELETE FROM mcp_clients WHERE name = $1")
            .bind(name)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }
}
