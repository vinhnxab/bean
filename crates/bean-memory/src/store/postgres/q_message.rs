//! Tin nhan (`messages`): append, lich su phan trang, record day du. Mirror cua sqlite/q_message.rs.

use async_trait::async_trait;
use sqlx::Row;

use super::PostgresStore;
use crate::store::shared::pg_limit;
use crate::store::{MessageRecord, StoreError, StoredMessage};
use crate::traits::traits::*;
use bean_types::{Message, SessionId};

#[async_trait]
impl MessageStore for PostgresStore {
    async fn append(&self, session: SessionId, msg: Message) -> Result<i64, StoreError> {
        let role_str = match msg.role {
            bean_types::Role::User => "user",
            bean_types::Role::Assistant => "assistant",
            bean_types::Role::Tool => "tool",
        };

        let content_json = serde_json::to_value(&msg)
            .map_err(|e| StoreError::Internal(format!("JSON error: {}", e)))?;
        // Mirror sqlite: text_for_search gộp cả tên/đối số tool — tìm kiếm được hành động.
        let text_for_search = msg.text_for_search();
        let title = crate::store::shared::title_from(&msg);
        let now = crate::store::shared::now_rfc3339();

        // Khoá hàng phiên trước khi INSERT: nhiều connection của pool có thể ghi
        // đồng thời vào một session (khác sqlite — single-writer worker). FOR UPDATE
        // nối đuôi các append theo thứ tự, nhờ đó seq cấp trong cùng transaction
        // không trùng (UNIQUE(session_id, seq) chỉ là lưới an toàn cuối cùng).
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT id FROM sessions WHERE id = $1 FOR UPDATE")
            .bind(session.get())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| {
                StoreError::Internal(format!("session {} không tồn tại", session.get()))
            })?;

        // seq cấp trong cùng câu INSERT (mirror sqlite/q_message.rs `append_message`).
        let result = sqlx::query(
            r#"INSERT INTO messages (session_id, seq, role, content_json, text_for_search, created_at)
               VALUES ($1, (SELECT COALESCE(MAX(seq), 0) + 1 FROM messages WHERE session_id = $1),
                       $2, $3, $4, $5)
               RETURNING id"#,
        )
        .bind(session.get())
        .bind(role_str)
        .bind(content_json)
        .bind(text_for_search)
        .bind(&now)
        .fetch_one(&mut *tx)
        .await?;

        // Tiêu đề lấy từ tin đầu tiên của người dùng (mục 8.1); chỉ đặt khi còn rỗng.
        sqlx::query(
            "UPDATE sessions SET updated_at = $2, \
             title = CASE WHEN title = '' AND $3::text IS NOT NULL THEN $3 ELSE title END \
             WHERE id = $1",
        )
        .bind(session.get())
        .bind(&now)
        .bind(title)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;

        let id: i64 = result.get("id");
        Ok(id)
    }

    async fn history(
        &self,
        session: SessionId,
        before_seq: Option<u64>,
        limit: usize,
    ) -> Result<Vec<Message>, StoreError> {
        let rows = if let Some(before) = before_seq {
            sqlx::query(
                r#"SELECT seq, role, content_json
                   FROM messages
                   WHERE session_id = $1 AND seq < $2
                   ORDER BY seq DESC LIMIT $3"#,
            )
            .bind(session.get())
            .bind(before as i64)
            .bind(pg_limit(limit))
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                r#"SELECT seq, role, content_json
                   FROM messages
                   WHERE session_id = $1
                   ORDER BY seq DESC LIMIT $2"#,
            )
            .bind(session.get())
            .bind(pg_limit(limit))
            .fetch_all(&self.pool)
            .await?
        };

        let mut messages: Vec<_> = rows
            .into_iter()
            .map(|row| {
                let content_json: serde_json::Value = row.get("content_json");
                serde_json::from_value(content_json).unwrap_or_else(|_| Message {
                    role: bean_types::Role::User,
                    text: None,
                    tool_calls: vec![],
                    tool_call_id: None,
                    is_error: false,
                    image: None,
                })
            })
            .collect();

        messages.reverse();
        Ok(messages)
    }

    async fn count(&self, session: SessionId) -> Result<u64, StoreError> {
        let result = sqlx::query("SELECT COUNT(*) as cnt FROM messages WHERE session_id = $1")
            .bind(session.get())
            .fetch_one(&self.pool)
            .await?;

        let cnt: i64 = result.get("cnt");
        Ok(cnt as u64)
    }

    async fn clear(&self, session: SessionId) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM messages WHERE session_id = $1")
            .bind(session.get())
            .execute(&self.pool)
            .await?;

        sqlx::query("UPDATE sessions SET summary = '' WHERE id = $1")
            .bind(session.get())
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    async fn message_by_id(&self, id: i64) -> Result<Option<MessageRecord>, StoreError> {
        let result = sqlx::query(
            r#"SELECT id, session_id, seq, role, content_json, created_at
               FROM messages WHERE id = $1"#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(result.map(|row| {
            let content_json: serde_json::Value = row.get("content_json");
            let msg = serde_json::from_value(content_json).unwrap_or_else(|_| Message {
                role: bean_types::Role::User,
                text: None,
                tool_calls: vec![],
                tool_call_id: None,
                is_error: false,
                image: None,
            });

            MessageRecord {
                id: row.get("id"),
                session_id: SessionId::new(row.get::<i64, _>("session_id")),
                seq: row.get::<i64, _>("seq") as u64,
                message: msg,
                created_at: row.get("created_at"),
            }
        }))
    }

    async fn list_message_records(
        &self,
        session: SessionId,
        before_seq: Option<u64>,
        limit: usize,
    ) -> Result<Vec<MessageRecord>, StoreError> {
        let rows = if let Some(before) = before_seq {
            sqlx::query(
                r#"SELECT id, session_id, seq, role, content_json, created_at
                   FROM messages
                   WHERE session_id = $1 AND seq < $2
                   ORDER BY seq DESC LIMIT $3"#,
            )
            .bind(session.get())
            .bind(before as i64)
            .bind(pg_limit(limit))
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                r#"SELECT id, session_id, seq, role, content_json, created_at
                   FROM messages
                   WHERE session_id = $1
                   ORDER BY seq DESC LIMIT $2"#,
            )
            .bind(session.get())
            .bind(pg_limit(limit))
            .fetch_all(&self.pool)
            .await?
        };

        let records = rows
            .into_iter()
            .map(|row| {
                let content_json: serde_json::Value = row.get("content_json");
                let msg = serde_json::from_value(content_json).unwrap_or_else(|_| Message {
                    role: bean_types::Role::User,
                    text: None,
                    tool_calls: vec![],
                    tool_call_id: None,
                    is_error: false,
                    image: None,
                });

                MessageRecord {
                    id: row.get("id"),
                    session_id: SessionId::new(row.get::<i64, _>("session_id")),
                    seq: row.get::<i64, _>("seq") as u64,
                    message: msg,
                    created_at: row.get("created_at"),
                }
            })
            .collect();

        Ok(records)
    }

    async fn list_messages(
        &self,
        session: SessionId,
        before_seq: Option<u64>,
        limit: usize,
    ) -> Result<Vec<StoredMessage>, StoreError> {
        let rows = if let Some(before) = before_seq {
            sqlx::query(
                r#"SELECT seq, role, content_json, created_at
                   FROM messages
                   WHERE session_id = $1 AND seq < $2
                   ORDER BY seq DESC LIMIT $3"#,
            )
            .bind(session.get())
            .bind(before as i64)
            .bind(pg_limit(limit))
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                r#"SELECT seq, role, content_json, created_at
                   FROM messages
                   WHERE session_id = $1
                   ORDER BY seq DESC LIMIT $2"#,
            )
            .bind(session.get())
            .bind(pg_limit(limit))
            .fetch_all(&self.pool)
            .await?
        };

        let mut messages: Vec<_> = rows
            .into_iter()
            .map(|row| {
                let content_json: serde_json::Value = row.get("content_json");
                let msg = serde_json::from_value(content_json).unwrap_or_else(|_| Message {
                    role: bean_types::Role::User,
                    text: None,
                    tool_calls: vec![],
                    tool_call_id: None,
                    is_error: false,
                    image: None,
                });

                StoredMessage {
                    seq: row.get::<i64, _>("seq") as u64,
                    message: msg,
                }
            })
            .collect();

        messages.reverse();
        Ok(messages)
    }

    async fn delete_before(&self, session: SessionId, before_seq: u64) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM messages WHERE session_id = $1 AND seq < $2")
            .bind(session.get())
            .bind(before_seq as i64)
            .execute(&self.pool)
            .await?;

        Ok(())
    }
}
