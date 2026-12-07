//! Ghi nhớ dài hạn (`memories`) — MemoryStore trait: FTS postgres (plainto_tsquery)
//! làm nền, cộng đường cosine khi pgvector sẵn sàng. Đường vector tách ở
//! `q_memory_hybrid.rs` (trần dòng + ranh giới nghiệp vụ).
//! Mirror của sqlite/q_memory_outbox.rs (phần memories).

use async_trait::async_trait;
use sqlx::Row;

use super::PostgresStore;
use super::q_memory_hybrid::{MemoryCandidate, VectorTarget};
use super::q_memory_merge::merge_and_normalize;
use crate::store::shared::pg_limit;
use crate::store::{MEMORY_SEARCH_LIMIT, MemoryRecord, MemorySearchHit, StoreError};
use crate::traits::traits::*;
use bean_llm::EmbedKind;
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
        // Nhúng best-effort (D31.3): provider lỗi / pgvector chưa cài là lưu với
        // embedding NULL — việc lưu ghi nhớ không bao giờ phụ thuộc vào embedder.
        let embedding: Option<String> = if self.vector_ready().await {
            self.embed_texts(EmbedKind::Passage, &[text])
                .await
                .map(|vectors| self.vector_text(&vectors[0]))
        } else {
            None
        };

        let result = if embedding.is_some() {
            sqlx::query(
                r#"INSERT INTO memories (text, tags, created_at, embedding)
                   VALUES ($1, $2, NOW()::text, $3::vector)
                   RETURNING id"#,
            )
            .bind(text)
            .bind(tags)
            .bind(embedding)
            .fetch_one(&self.pool)
            .await?
        } else {
            sqlx::query(
                r#"INSERT INTO memories (text, tags, created_at)
                   VALUES ($1, $2, NOW()::text)
                   RETURNING id"#,
            )
            .bind(text)
            .bind(tags)
            .fetch_one(&self.pool)
            .await?
        };

        let id: i64 = result.get("id");
        Ok(id as u64)
    }

    async fn memory_search(
        &self,
        query: &str,
        exclude_current_run_of: Option<SessionId>,
    ) -> Result<Vec<MemorySearchHit>, StoreError> {
        // 1) Nền FTS — hành vi M33, luôn chạy (hybrid chỉ cộng thêm, không thay).
        let fts_rows = sqlx::query(
            r#"SELECT id, text
               FROM memories
               WHERE text @@ plainto_tsquery('english', $1)
                  OR tags @@ plainto_tsquery('english', $1)
               ORDER BY created_at DESC LIMIT $2"#,
        )
        .bind(query)
        .bind(pg_limit(MEMORY_SEARCH_LIMIT))
        .fetch_all(&self.pool)
        .await?;

        let candidates: Vec<MemoryCandidate> = fts_rows
            .into_iter()
            .map(|row| MemoryCandidate {
                id: row.get("id"),
                session_id: 0,
                text: row.get("text"),
                sim: None,
            })
            .collect();

        // 2) Vector memories (M34): cosine top-K khi embedder + cột sẵn sàng.
        let memory_vectors = self
            .search_vector_candidates(EmbedKind::Query, query, VectorTarget::Memories)
            .await;
        let mut message_vectors = Vec::new();
        if self.search_history {
            message_vectors = self
                .search_vector_candidates(
                    EmbedKind::Query,
                    query,
                    VectorTarget::Messages {
                        exclude_session: exclude_current_run_of.map(|session| session.get()),
                    },
                )
                .await;
        }

        Ok(merge_and_normalize(
            candidates,
            memory_vectors,
            message_vectors,
        ))
    }
}
