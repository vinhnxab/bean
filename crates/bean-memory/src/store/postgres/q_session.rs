//! Phien (`sessions`): tao/tim/archive/xoa, summary, danh sach phien cho UI. Mirror cua sqlite/q_session.rs.

use async_trait::async_trait;
use sqlx::Row;

use super::PostgresStore;
use crate::store::shared::pg_limit;
use crate::store::{ScheduledTask, SessionInfo, SessionSummary, StoreError};
use crate::traits::traits::*;
use bean_types::SessionId;

#[async_trait]
impl SessionStore for PostgresStore {
    async fn session_info(&self, session: SessionId) -> Result<Option<SessionInfo>, StoreError> {
        let result = sqlx::query(
            r#"SELECT id, channel, chat_id, user_id, archived
               FROM sessions WHERE id = $1"#,
        )
        .bind(session.get())
        .fetch_optional(&self.pool)
        .await?;

        Ok(result.map(|row| SessionInfo {
            id: SessionId::new(row.get("id")),
            channel: row.get("channel"),
            chat_id: row.get("chat_id"),
            user_id: row.get("user_id"),
            archived: row.get::<i32, _>("archived") != 0,
        }))
    }

    async fn ensure_session(
        &self,
        channel: &str,
        chat_id: &str,
        title: &str,
    ) -> Result<SessionId, StoreError> {
        self.ensure_session_for_user(channel, chat_id, "", title)
            .await
    }

    async fn ensure_session_for_user(
        &self,
        channel: &str,
        chat_id: &str,
        user_id: &str,
        title: &str,
    ) -> Result<SessionId, StoreError> {
        // Tìm phiên active (archived = 0) của (channel, chat_id)
        // Nếu user_id khác, cập nhật nó (tái gắn ownership)
        let found = sqlx::query_as::<_, (i64,)>(
            r#"SELECT id FROM sessions
               WHERE channel = $1 AND chat_id = $2 AND archived = 0
               AND ($3 = '' OR user_id = '' OR user_id = $3)
               ORDER BY id DESC LIMIT 1"#,
        )
        .bind(channel)
        .bind(chat_id)
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;

        if let Some((id,)) = found {
            // Nếu user_id không rỗng, cập nhật ownership
            if !user_id.is_empty() {
                sqlx::query(
                    r#"UPDATE sessions SET user_id = $1
                       WHERE id = $2 AND (user_id = '' OR user_id = $1)"#,
                )
                .bind(user_id)
                .bind(id)
                .execute(&self.pool)
                .await?;
            }
            return Ok(SessionId::new(id));
        }

        // Phiên chưa tồn tại, tạo mới
        let now = crate::store::shared::now_rfc3339();
        let result = sqlx::query(
            r#"INSERT INTO sessions
               (channel, chat_id, user_id, title, archived, summary, created_at, updated_at)
               VALUES ($1, $2, $3, $4, 0, '', $5, $5)
               RETURNING id"#,
        )
        .bind(channel)
        .bind(chat_id)
        .bind(user_id)
        .bind(title)
        .bind(&now)
        .fetch_one(&self.pool)
        .await?;

        let id: i64 = result.get("id");
        Ok(SessionId::new(id))
    }

    async fn archive_session(&self, session: SessionId) -> Result<(), StoreError> {
        sqlx::query("UPDATE sessions SET archived = 1, updated_at = NOW()::text WHERE id = $1")
            .bind(session.get())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn save_summary(&self, session: SessionId, summary: &str) -> Result<(), StoreError> {
        sqlx::query("UPDATE sessions SET summary = $1, updated_at = NOW()::text WHERE id = $2")
            .bind(summary)
            .bind(session.get())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn create_session(
        &self,
        channel: &str,
        chat_id: &str,
        user_id: &str,
        title: &str,
    ) -> Result<SessionId, StoreError> {
        // Mirror sqlite/q_message.rs `create_session_row`: chỉ INSERT, KHÔNG archive
        // các phiên cũ (việc archive là trách nhiệm của `/new` ở Router). `user_id`
        // bắt buộc lưu — REST PATCH/DELETE lọc ownership theo cột này.
        let result = sqlx::query(
            r#"INSERT INTO sessions (channel, chat_id, user_id, title, archived, summary, created_at, updated_at)
               VALUES ($1, $2, $3, $4, 0, '', NOW()::text, NOW()::text)
               RETURNING id"#,
        )
        .bind(channel)
        .bind(chat_id)
        .bind(user_id)
        .bind(title)
        .fetch_one(&self.pool)
        .await?;

        let id: i64 = result.get("id");
        Ok(SessionId::new(id))
    }

    async fn session_summary(
        &self,
        session: SessionId,
    ) -> Result<Option<SessionSummary>, StoreError> {
        // Chọn đủ cột mà `SessionSummary` map (channel/chat_id trước đây thiếu khỏi
        // SELECT dù row.get() đọc chúng).
        let result = sqlx::query(
            "SELECT id, channel, chat_id, user_id, title, archived, summary, created_at, updated_at \
             FROM sessions WHERE id = $1",
        )
        .bind(session.get())
        .fetch_optional(&self.pool)
        .await?;

        Ok(result.map(|row| SessionSummary {
            id: SessionId::new(row.get("id")),
            channel: row.get("channel"),
            chat_id: row.get("chat_id"),
            user_id: row.get("user_id"),
            title: row.get("title"),
            archived: row.get::<i32, _>("archived") != 0,
            created_at: row.get("created_at"),
            updated_at: row.get("updated_at"),
        }))
    }

    async fn find_active_session(
        &self,
        channel: &str,
        chat_id: &str,
    ) -> Result<Option<SessionId>, StoreError> {
        let result = sqlx::query(
            r#"SELECT id FROM sessions
               WHERE channel = $1 AND chat_id = $2 AND archived = 0
               ORDER BY updated_at DESC LIMIT 1"#,
        )
        .bind(channel)
        .bind(chat_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(result.map(|row| SessionId::new(row.get("id"))))
    }

    async fn list_tasks(&self) -> Result<Vec<ScheduledTask>, StoreError> {
        // Dùng chung SELECT/row-map với q_task.rs (mirror sqlite `list_tasks`) —
        // một nguồn chân lý cho schema `scheduled_tasks`.
        super::q_task::list_all(&self.pool).await
    }

    async fn list_sessions(
        &self,
        user_id: &str,
        query: Option<&str>,
        archived: Option<bool>,
        limit: usize,
    ) -> Result<Vec<SessionSummary>, StoreError> {
        let query = query.unwrap_or_default();
        // `LOWER()` của PostgreSQL gập cả Unicode (khác LIKE của SQLite chỉ gập ASCII
        // nên sqlite phải dùng workaround `bean_lower` — K7): tìm "TỔNG" vẫn thấy
        // "Tổng" ngay trên server. `%`/`_` trong query vẫn là wildcard như sqlite.
        let pattern = format!("%{query}%");
        let rows = sqlx::query(
            r#"SELECT id, channel, chat_id, user_id, title, archived, created_at, updated_at
               FROM sessions
               WHERE user_id = $1
                 AND ($2::INTEGER IS NULL OR archived = $2)
                 AND ($3 = '' OR LOWER(title) LIKE LOWER($4))
               ORDER BY updated_at DESC
               LIMIT $5"#,
        )
        .bind(user_id)
        .bind(archived.map(i32::from))
        .bind(query)
        .bind(pattern)
        .bind(pg_limit(limit))
        .fetch_all(&self.pool)
        .await?;

        let summaries = rows
            .into_iter()
            .map(|row| SessionSummary {
                id: SessionId::new(row.get("id")),
                channel: row.get("channel"),
                chat_id: row.get("chat_id"),
                user_id: row.get("user_id"),
                title: row.get("title"),
                archived: row.get::<i32, _>("archived") != 0,
                created_at: row.get("created_at"),
                updated_at: row.get("updated_at"),
            })
            .collect();

        Ok(summaries)
    }

    async fn update_session(
        &self,
        session: SessionId,
        user_id: &str,
        title: Option<&str>,
        archived: Option<bool>,
    ) -> Result<bool, StoreError> {
        // Chặn IDOR khớp sqlite: chỉ chủ phiên (`user_id`) được đổi — client có thể
        // gửi session của người khác qua REST, WHERE phải lọc cả ownership.
        let changed = sqlx::query(
            "UPDATE sessions \
                SET title = COALESCE($2, title), archived = COALESCE($3, archived), \
                    updated_at = $4 \
              WHERE id = $1 AND user_id = $5",
        )
        .bind(session.get())
        .bind(title)
        .bind(archived.map(i32::from))
        .bind(crate::store::shared::now_rfc3339())
        .bind(user_id)
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(changed > 0)
    }

    async fn delete_session(&self, session: SessionId, user_id: &str) -> Result<bool, StoreError> {
        let rows = sqlx::query("DELETE FROM sessions WHERE id = $1 AND user_id = $2")
            .bind(session.get())
            .bind(user_id)
            .execute(&self.pool)
            .await?
            .rows_affected();

        Ok(rows > 0)
    }

    async fn summary(&self, session: SessionId) -> Result<Option<String>, StoreError> {
        let result = sqlx::query("SELECT summary FROM sessions WHERE id = $1")
            .bind(session.get())
            .fetch_optional(&self.pool)
            .await?;

        // Hợp đồng như sqlite: summary rỗng (chưa tóm tắt) ⇒ `None`.
        Ok(result.and_then(|row| {
            let summary: String = row.get("summary");
            (!summary.is_empty()).then_some(summary)
        }))
    }
}
