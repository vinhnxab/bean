//! Lịch sử quyết định xác nhận — bảng `confirm_log` (S4). Mirror của sqlite/q_confirm.rs.
//!
//! Mỗi quyết định confirm ghi đúng **một** hàng: `confirm_id` UNIQUE nên lần ghi
//! đầu thắng (ON CONFLICT DO NOTHING), khớp quy tắc "ai phản hồi đầu tiên thắng"
//! của registry. Bản ghi là nguồn để lịch sử phiên (REST) render lại thẻ confirm
//! đã chốt — xem pitfall 16: trạng thái WS không phải nguồn sự thật.

use async_trait::async_trait;
use sqlx::Row;

use super::PostgresStore;
use crate::store::{ConfirmLogEntry, StoreError};
use crate::traits::traits::*;
use bean_types::SessionId;

#[async_trait]
impl ConfirmLogStore for PostgresStore {
    async fn record_confirm(&self, entry: &ConfirmLogEntry) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO confirm_log (\
               session_id, run_id, confirm_id, tool, risk, prompt, outcome, decided_by, role, \
               created_at, resolved_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
             ON CONFLICT (confirm_id) DO NOTHING",
        )
        .bind(entry.session_id.get())
        .bind(&entry.run_id)
        .bind(&entry.confirm_id)
        .bind(&entry.tool)
        .bind(&entry.risk)
        .bind(&entry.prompt)
        .bind(&entry.outcome)
        .bind(&entry.decided_by)
        .bind(&entry.role)
        .bind(&entry.created_at)
        .bind(&entry.resolved_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn list_session_confirms(
        &self,
        session_id: SessionId,
    ) -> Result<Vec<ConfirmLogEntry>, StoreError> {
        let rows = sqlx::query(
            "SELECT session_id, run_id, confirm_id, tool, risk, prompt, outcome, decided_by, \
                    role, created_at, resolved_at \
             FROM confirm_log WHERE session_id = $1 ORDER BY resolved_at, id",
        )
        .bind(session_id.get())
        .map(|row: sqlx::postgres::PgRow| {
            Ok(ConfirmLogEntry {
                session_id: SessionId::new(row.get::<i64, _>("session_id")),
                run_id: row.get("run_id"),
                confirm_id: row.get("confirm_id"),
                tool: row.get("tool"),
                risk: row.get("risk"),
                prompt: row.get("prompt"),
                outcome: row.get("outcome"),
                decided_by: row.get("decided_by"),
                role: row.get("role"),
                created_at: row.get("created_at"),
                resolved_at: row.get("resolved_at"),
            })
        })
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().collect()
    }
}
