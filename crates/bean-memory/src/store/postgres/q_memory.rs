//! Ghi nho dai han (`memories`) + FTS postgres (plainto_tsquery). Mirror cua sqlite/q_memory_outbox.rs (phan memories).

use async_trait::async_trait;
use sqlx::Row;

use super::PostgresStore;
use crate::store::shared::pg_limit;
use crate::store::{MemoryRecord, MemorySearchHit, StoreError};
use crate::traits::traits::*;
use bean_types::SessionId;

#[async_trait]
impl MemoryStore for PostgresStore {
    async fn list_memories(
        &self,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MemoryRecord>, StoreError> {
        let rows = if let Some(q) = query {
            sqlx::query(
                r#"SELECT id, text, tags, created_at
                   FROM memories
                   WHERE text @@ plainto_tsquery('english', $1)
                      OR tags @@ plainto_tsquery('english', $1)
                   ORDER BY created_at DESC LIMIT $2"#,
            )
            .bind(q)
            .bind(pg_limit(limit))
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                "SELECT id, text, tags, created_at FROM memories ORDER BY created_at DESC LIMIT $1",
            )
            .bind(pg_limit(limit))
            .fetch_all(&self.pool)
            .await?
        };

        let records = rows
            .into_iter()
            .map(|row| MemoryRecord {
                id: row.get::<i64, _>("id") as u64,
                text: row.get("text"),
                tags: row.get("tags"),
                created_at: row.get("created_at"),
            })
            .collect();

        Ok(records)
    }

    async fn delete_memory(&self, id: u64) -> Result<bool, StoreError> {
        let rows = sqlx::query("DELETE FROM memories WHERE id = $1")
            .bind(id as i64)
            .execute(&self.pool)
            .await?
            .rows_affected();

        Ok(rows > 0)
    }

    async fn memory_save(&self, text: &str, tags: &str) -> Result<u64, StoreError> {
        let result = sqlx::query(
            r#"INSERT INTO memories (text, tags, created_at)
               VALUES ($1, $2, NOW()::text)
               RETURNING id"#,
        )
        .bind(text)
        .bind(tags)
        .fetch_one(&self.pool)
        .await?;

        let id: i64 = result.get("id");
        Ok(id as u64)
    }

    async fn memory_search(
        &self,
        query: &str,
        _exclude_current_run_of: Option<SessionId>,
    ) -> Result<Vec<MemorySearchHit>, StoreError> {
        let rows = sqlx::query(
            r#"SELECT id, text, tags, created_at
               FROM memories
               WHERE text @@ plainto_tsquery('english', $1)
                  OR tags @@ plainto_tsquery('english', $1)
               ORDER BY created_at DESC LIMIT 20"#,
        )
        .bind(query)
        .fetch_all(&self.pool)
        .await?;

        let hits = rows
            .into_iter()
            .map(|row| MemorySearchHit {
                score: 1.0,
                text: row.get("text"),
                source: crate::store::MemorySource::Memories,
            })
            .collect();

        Ok(hits)
    }
}
