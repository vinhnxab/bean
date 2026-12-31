//! Đường vector của hybrid search (M34): truy vấn cosine pgvector trên `memories`
//! và `messages` (K5). Chính sách gộp điểm tách ở `q_memory_merge.rs` — trần 300
//! dòng/file truy vấn được test kiến trúc đo thật.

use sqlx::Row;

use super::PostgresStore;
use bean_llm::EmbedKind;

/// Một kết quả gộp giữa FTS và vector trước khi chuẩn hoá điểm.
pub(super) struct MemoryCandidate {
    pub(super) id: i64,
    /// Chỉ có ý nghĩa khi ứng viên đến từ `messages` (source Message).
    pub(super) session_id: i64,
    pub(super) text: String,
    /// Điểm thô: cosine similarity (vector) — FTS-only gán `None`.
    pub(super) sim: Option<f32>,
}

/// Bảng đích của truy vấn cosine — chọn bảng **tường minh** (bản đầu chọn theo
/// `exclude_session.is_some()`: tìm messages không loại lượt thì lại quét nhầm
/// `memories` — lỗi thật bắt được bằng test K5).
pub(super) enum VectorTarget {
    Memories,
    /// Lịch sử hội thoại; `exclude_session` loại lượt đang chạy của phiên đó (K5:
    /// mọi message sau message `user` cuối cùng).
    Messages {
        exclude_session: Option<i64>,
    },
}

impl PostgresStore {
    /// Cosine top-K trên một bảng có cột `embedding`.
    pub(super) async fn search_vector_candidates(
        &self,
        kind: EmbedKind,
        query: &str,
        target: VectorTarget,
    ) -> Vec<MemoryCandidate> {
        if !self.vector_ready().await {
            return Vec::new();
        }
        let Some(vectors) = self.embed_texts(kind, &[query]).await else {
            return Vec::new();
        };
        let query_vector = self.vector_text(&vectors[0]);

        let rows_result = match &target {
            VectorTarget::Memories => {
                sqlx::query(
                    r#"SELECT id, text, (1 - (embedding <=> $1::vector))::float8 AS sim
                       FROM memories
                       WHERE embedding IS NOT NULL
                       ORDER BY embedding <=> $1::vector
                       LIMIT 20"#,
                )
                .bind(&query_vector)
                .fetch_all(&self.pool)
                .await
            }
            VectorTarget::Messages { exclude_session } => match exclude_session {
                // K5: `Some(id)` — loại mọi message của lượt hiện tại (seq > seq của
                // message `user` cuối cùng trong phiên đó). Điều kiện phải nhúng SẴN
                // trong SQL: bind NULL cho `session_id = $2` là NULL trong logic ba
                // giá trị ⇒ `NOT (NULL AND …)` = NULL ⇒ lọc mất TOÀN BỘ hàng (lỗi
                // thật, bắt được bằng test K5 lượt poll không exclusion).
                Some(session) => {
                    sqlx::query(
                        r#"SELECT id, session_id, text_for_search,
                                  (1 - (embedding <=> $1::vector))::float8 AS sim
                           FROM messages
                           WHERE embedding IS NOT NULL AND role IN ('user', 'assistant')
                             AND NOT (session_id = $2::bigint
                                      AND seq > (SELECT COALESCE(MAX(seq), 0) FROM messages
                                                 WHERE session_id = $2::bigint AND role = 'user'))
                           ORDER BY embedding <=> $1::vector
                           LIMIT 10"#,
                    )
                    .bind(&query_vector)
                    .bind(session)
                    .fetch_all(&self.pool)
                    .await
                }
                None => {
                    sqlx::query(
                        r#"SELECT id, session_id, text_for_search,
                                  (1 - (embedding <=> $1::vector))::float8 AS sim
                           FROM messages
                           WHERE embedding IS NOT NULL AND role IN ('user', 'assistant')
                           ORDER BY embedding <=> $1::vector
                           LIMIT 10"#,
                    )
                    .bind(&query_vector)
                    .fetch_all(&self.pool)
                    .await
                }
            },
        };

        let rows = match rows_result {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "Vector query failed, using full-text results only");
                return Vec::new();
            }
        };

        rows.into_iter()
            .map(|row| {
                let (text, session_id) = match target {
                    VectorTarget::Memories => (row.get("text"), 0),
                    VectorTarget::Messages { .. } => {
                        (row.get("text_for_search"), row.get("session_id"))
                    }
                };
                MemoryCandidate {
                    id: row.get("id"),
                    session_id,
                    text,
                    sim: Some(row.get::<f64, _>("sim") as f32),
                }
            })
            .collect()
    }
}
