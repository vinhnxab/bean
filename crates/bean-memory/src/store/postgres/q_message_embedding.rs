//! Nhúng embedding cho tin nhắn (M34, D31.3): fire-and-forget sau khi message đã
//! commit. Tách khỏi `q_message.rs` theo ranh giới nghiệp vụ (trần 300 dòng/file
//! truy vấn được test kiến trúc đo thật).

use bean_llm::EmbedKind;
use bean_types::Role;

use super::PostgresStore;

impl PostgresStore {
    /// Nhúng tin nhắn **bất đồng bộ**: chỉ chạy khi
    /// `[embedding].search_history` bật và cột `embedding` sẵn sàng. Task con là
    /// fire-and-forget — khi Bean tắt giữa chừng chỉ mất một vector (NULL),
    /// không hỏng dữ liệu; probe giá rẻ (chạy thật đúng một lần, sau là cache).
    pub(super) async fn spawn_message_embedding(&self, id: i64, role: Role, text: &str) {
        if !self.search_history || text.is_empty() {
            return;
        }
        if !matches!(role, Role::User | Role::Assistant) {
            return;
        }
        if !self.vector_ready().await {
            return;
        }
        let Some(embedder) = self.embedder.clone() else {
            return;
        };
        let pool = self.pool.clone();
        let dims = self.embedding_dims;
        let text = crate::store::shared::truncate_chars(text, self.embedding_max_chars);
        tokio::spawn(async move {
            match embedder.embed(EmbedKind::Passage, &[text]).await {
                Ok(vectors) if vectors[0].len() as u32 == dims => {
                    let parts: Vec<String> = vectors[0].iter().map(|v| format!("{v}")).collect();
                    let vector_text = format!("[{}]", parts.join(","));
                    if let Err(error) =
                        sqlx::query("UPDATE messages SET embedding = $2::vector WHERE id = $1")
                            .bind(id)
                            .bind(vector_text)
                            .execute(&pool)
                            .await
                    {
                        tracing::warn!(id, %error, "Failed to update message embedding");
                    }
                }
                Ok(_) => {
                    tracing::warn!(id, "Skipping message embedding with unexpected dimensions")
                }
                Err(error) => tracing::warn!(id, %error, "Skipping failed message embedding"),
            }
        });
    }
}
