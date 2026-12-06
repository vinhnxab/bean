//! Hộp thư đi (`outbox`): tin chủ động gửi lỗi, thử lại sau. Mirror ngữ nghĩa của
//! `sqlite/q_memory_outbox.rs`: `next_attempt_at` quyết định lượt gửi lại (due khi
//! <= now), `last_error` cắt 1000 ký tự phục vụ điều tra. Schema PG đã có đủ cột
//! (xem `20250102_init.sql` — M32 mirror schema sqlite).

use async_trait::async_trait;
use sqlx::Row;

use super::PostgresStore;
use crate::store::shared::{now_rfc3339, pg_limit, truncate_chars};
use crate::store::types::{OutboxEntry, StoreError};
use crate::traits::traits::*;

/// id `u64` của trait → BIGINT của PG; chặn tràn với lỗi đọc được.
fn id_to_sql(id: u64) -> Result<i64, StoreError> {
    i64::try_from(id).map_err(|_| StoreError::Internal("outbox.id vượt giới hạn".into()))
}

#[async_trait]
impl OutboxStore for PostgresStore {
    async fn enqueue_outbound(
        &self,
        channel: &str,
        chat_id: &str,
        payload: &bean_types::Outbound,
        next_attempt_at: &str,
    ) -> Result<u64, StoreError> {
        let payload_json = serde_json::to_value(payload)
            .map_err(|error| StoreError::Internal(format!("serialize outbox payload: {error}")))?;
        let row = sqlx::query(
            "INSERT INTO outbox (channel, chat_id, payload_json, attempts, next_attempt_at, \
                    last_error, created_at) \
             VALUES ($1, $2, $3, 0, $4, '', $5) \
             RETURNING id",
        )
        .bind(channel)
        .bind(chat_id)
        .bind(payload_json)
        .bind(next_attempt_at)
        .bind(now_rfc3339())
        .fetch_one(&self.pool)
        .await?;
        let id: i64 = row.get("id");
        u64::try_from(id).map_err(|_| StoreError::Internal("outbox.id âm".into()))
    }

    async fn due_outbox(&self, now: &str, limit: usize) -> Result<Vec<OutboxEntry>, StoreError> {
        // Chỉ tin `next_attempt_at <= now` — created_at chỉ là thứ tự phát hành
        // (khớp sqlite `load_due_outbox`).
        let rows = sqlx::query(
            "SELECT id, channel, chat_id, payload_json, attempts, next_attempt_at, \
                    last_error, created_at \
             FROM outbox WHERE next_attempt_at <= $1 \
             ORDER BY created_at, id LIMIT $2",
        )
        .bind(now)
        .bind(pg_limit(limit))
        .fetch_all(&self.pool)
        .await?;
        let mut entries = Vec::with_capacity(rows.len());
        for row in &rows {
            let id: i64 = row.get("id");
            let attempts: i32 = row.get("attempts");
            let payload_json: serde_json::Value = row.get("payload_json");
            let payload =
                serde_json::from_value::<bean_types::Outbound>(payload_json).map_err(|error| {
                    StoreError::Internal(format!("outbox id={id} payload hỏng: {error}"))
                })?;
            entries.push(OutboxEntry {
                id: u64::try_from(id).map_err(|_| StoreError::Internal("outbox.id âm".into()))?,
                channel: row.get("channel"),
                chat_id: row.get("chat_id"),
                payload,
                attempts: attempts.max(0) as u32,
                next_attempt_at: row.get("next_attempt_at"),
                last_error: row.get("last_error"),
                created_at: row.get("created_at"),
            });
        }
        Ok(entries)
    }

    async fn complete_outbox(&self, id: u64) -> Result<(), StoreError> {
        // Gửi xong là xoá — outbox là hàng đợi, không phải lịch sử (khớp sqlite).
        sqlx::query("DELETE FROM outbox WHERE id = $1")
            .bind(id_to_sql(id)?)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn retry_outbox(
        &self,
        id: u64,
        next_attempt_at: &str,
        last_error: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE outbox SET attempts = attempts + 1, next_attempt_at = $2, last_error = $3 \
             WHERE id = $1",
        )
        .bind(id_to_sql(id)?)
        .bind(next_attempt_at)
        // Khớp sqlite: lỗi cắt 1000 ký tự để một payload hỏng không phình DB.
        .bind(truncate_chars(last_error, 1_000))
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
