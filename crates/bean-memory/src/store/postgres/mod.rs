//! PostgreSQL implementation of Store trait
//!
//! Chuyển từ SQLite blocking API sang PostgreSQL async API (sqlx).
//! Mỗi trait method là async, không cần worker thread riêng.

mod queries;

use async_trait::async_trait;
use bean_db::DbPool;
use bean_llm::LlmProvider;
use bean_types::{Config, SessionId};
use sqlx::Row;
use tracing::info;

use crate::traits::traits::*;
use crate::StoreError;

pub struct PostgresStore {
    pool: DbPool,
}

impl PostgresStore {
    pub fn new(pool: DbPool) -> Self {
        Self { pool }
    }
}

// Implement SessionStore trait
#[async_trait]
impl SessionStore for PostgresStore {
    async fn create_session(
        &self,
        channel: &str,
        chat_id: &str,
        title: &str,
    ) -> Result<SessionId, StoreError> {
        let result = sqlx::query(
            r#"
            INSERT INTO sessions (channel, chat_id, title, created_at, updated_at)
            VALUES ($1, $2, $3, NOW()::text, NOW()::text)
            ON CONFLICT (channel, chat_id) DO UPDATE
            SET archived = 0, updated_at = NOW()::text
            RETURNING id
            "#,
        )
        .bind(channel)
        .bind(chat_id)
        .bind(title)
        .fetch_one(&self.pool)
        .await?;

        let id: i64 = result.get("id");
        Ok(SessionId::new(id))
    }

    async fn get_session(
        &self,
        channel: &str,
        chat_id: &str,
    ) -> Result<Option<SessionId>, StoreError> {
        let result = sqlx::query(
            r#"
            SELECT id FROM sessions
            WHERE channel = $1 AND chat_id = $2 AND archived = 0
            ORDER BY updated_at DESC
            LIMIT 1
            "#,
        )
        .bind(channel)
        .bind(chat_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(result.map(|row| SessionId::new(row.get::<i64, _>("id"))))
    }

    async fn list_sessions(
        &self,
        channel: &str,
        chat_id: &str,
        archived: Option<bool>,
        limit: usize,
    ) -> Result<Vec<crate::SessionSummary>, StoreError> {
        let archived_filter = match archived {
            Some(true) => 1,
            Some(false) => 0,
            None => -1, // both
        };

        let query_str = if archived_filter == -1 {
            r#"
            SELECT id, title, archived, created_at, updated_at, summary
            FROM sessions
            WHERE channel = $1 AND chat_id = $2
            ORDER BY updated_at DESC
            LIMIT $3
            "#
        } else {
            r#"
            SELECT id, title, archived, created_at, updated_at, summary
            FROM sessions
            WHERE channel = $1 AND chat_id = $2 AND archived = $3
            ORDER BY updated_at DESC
            LIMIT $4
            "#
        };

        let rows = if archived_filter == -1 {
            sqlx::query(query_str)
                .bind(channel)
                .bind(chat_id)
                .bind(limit as i64)
                .fetch_all(&self.pool)
                .await?
        } else {
            sqlx::query(query_str)
                .bind(channel)
                .bind(chat_id)
                .bind(archived_filter)
                .bind(limit as i64)
                .fetch_all(&self.pool)
                .await?
        };

        let summaries = rows
            .into_iter()
            .map(|row| crate::SessionSummary {
                id: SessionId::new(row.get::<i64, _>("id")),
                title: row.get("title"),
                archived: row.get::<i32, _>("archived") != 0,
                created_at: row.get("created_at"),
                updated_at: row.get("updated_at"),
                summary: row.get("summary"),
            })
            .collect();

        Ok(summaries)
    }

    async fn update_session_title(
        &self,
        session: SessionId,
        title: &str,
    ) -> Result<(), StoreError> {
        sqlx::query("UPDATE sessions SET title = $1, updated_at = NOW()::text WHERE id = $2")
            .bind(title)
            .bind(session.0 as i64)
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    async fn archive_session(&self, session: SessionId) -> Result<(), StoreError> {
        sqlx::query("UPDATE sessions SET archived = 1, updated_at = NOW()::text WHERE id = $1")
            .bind(session.0 as i64)
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    async fn delete_session(&self, session: SessionId) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM sessions WHERE id = $1")
            .bind(session.0 as i64)
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    async fn update_session_summary(
        &self,
        session: SessionId,
        summary: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE sessions SET summary = $1, updated_at = NOW()::text WHERE id = $2",
        )
        .bind(summary)
        .bind(session.0 as i64)
        .execute(&self.pool)
        .await?;

        Ok(())
    }
}

// Implement MessageStore trait
#[async_trait]
impl MessageStore for PostgresStore {
    async fn append_message(
        &self,
        session: SessionId,
        seq: u64,
        message: &bean_types::Message,
    ) -> Result<(), StoreError> {
        let role_str = match message.role {
            bean_types::Role::User => "user",
            bean_types::Role::Assistant => "assistant",
            bean_types::Role::Tool => "tool",
        };

        let content_json = serde_json::to_value(message)
            .map_err(|e| StoreError::SerializationError(e.to_string()))?;

        let text_for_search = message.text.as_deref().unwrap_or("");

        sqlx::query(
            r#"
            INSERT INTO messages (session_id, seq, role, content_json, text_for_search, created_at)
            VALUES ($1, $2, $3, $4, $5, NOW()::text)
            "#,
        )
        .bind(session.0 as i64)
        .bind(seq as i64)
        .bind(role_str)
        .bind(content_json)
        .bind(text_for_search)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn get_messages(
        &self,
        session: SessionId,
        limit: usize,
    ) -> Result<Vec<crate::StoredMessage>, StoreError> {
        let rows = sqlx::query(
            r#"
            SELECT seq, role, content_json, created_at
            FROM messages
            WHERE session_id = $1
            ORDER BY seq DESC
            LIMIT $2
            "#,
        )
        .bind(session.0 as i64)
        .bind(limit as i64)
        .fetch_all(&self.pool)
        .await?;

        let mut messages: Vec<_> = rows
            .into_iter()
            .map(|row| {
                let content_json: serde_json::Value = row.get("content_json");
                let msg: bean_types::Message = serde_json::from_value(content_json)
                    .unwrap_or_else(|_| bean_types::Message {
                        role: bean_types::Role::User,
                        text: None,
                        tool_calls: vec![],
                        tool_call_id: None,
                        is_error: false,
                    });

                crate::StoredMessage {
                    seq: row.get::<i64, _>("seq") as u64,
                    message: msg,
                    created_at: row.get("created_at"),
                }
            })
            .collect();

        messages.reverse(); // Return in ascending order
        Ok(messages)
    }

    async fn search_messages(
        &self,
        session: SessionId,
        query: &str,
        limit: usize,
    ) -> Result<Vec<(u64, String)>, StoreError> {
        let rows = sqlx::query(
            r#"
            SELECT seq, text_for_search
            FROM messages
            WHERE session_id = $1
            AND text_for_search @@ plainto_tsquery('english', $2)
            ORDER BY seq DESC
            LIMIT $3
            "#,
        )
        .bind(session.0 as i64)
        .bind(query)
        .bind(limit as i64)
        .fetch_all(&self.pool)
        .await?;

        let results = rows
            .into_iter()
            .map(|row| (row.get::<i64, _>("seq") as u64, row.get("text_for_search")))
            .collect();

        Ok(results)
    }

    async fn delete_messages_after(&self, session: SessionId, seq: u64) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM messages WHERE session_id = $1 AND seq >= $2")
            .bind(session.0 as i64)
            .bind(seq as i64)
            .execute(&self.pool)
            .await?;

        Ok(())
    }
}

// Implement MemoryStore trait
#[async_trait]
impl MemoryStore for PostgresStore {
    async fn save_memory(
        &self,
        text: &str,
        tags: &str,
    ) -> Result<crate::MemoryRecord, StoreError> {
        let result = sqlx::query(
            r#"
            INSERT INTO memories (text, tags, created_at)
            VALUES ($1, $2, NOW()::text)
            RETURNING id, created_at
            "#,
        )
        .bind(text)
        .bind(tags)
        .fetch_one(&self.pool)
        .await?;

        Ok(crate::MemoryRecord {
            id: result.get::<i64, _>("id") as u64,
            text: text.to_string(),
            tags: tags.to_string(),
            created_at: result.get("created_at"),
        })
    }

    async fn search_memories(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<crate::MemorySearchHit>, StoreError> {
        let rows = sqlx::query(
            r#"
            SELECT id, text, tags, created_at
            FROM memories
            WHERE text @@ plainto_tsquery('english', $1)
            OR tags @@ plainto_tsquery('english', $1)
            ORDER BY created_at DESC
            LIMIT $2
            "#,
        )
        .bind(query)
        .bind(limit as i64)
        .fetch_all(&self.pool)
        .await?;

        let hits = rows
            .into_iter()
            .map(|row| crate::MemorySearchHit {
                id: row.get::<i64, _>("id") as u64,
                text: row.get("text"),
                tags: row.get("tags"),
                created_at: row.get("created_at"),
                relevance: 1.0, // TODO: proper scoring
            })
            .collect();

        Ok(hits)
    }

    async fn delete_memory(&self, id: u64) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM memories WHERE id = $1")
            .bind(id as i64)
            .execute(&self.pool)
            .await?;

        Ok(())
    }
}

// Stub implementations for other traits (will be completed in subsequent commits)
#[async_trait]
impl TaskStore for PostgresStore {
    async fn create_task(&self, _task: &crate::NewScheduledTask) -> Result<u64, StoreError> {
        todo!("TaskStore implementation pending")
    }
}

#[async_trait]
impl WorkStore for PostgresStore {
    async fn create_project(&self, _name: &str, _desc: &str) -> Result<u64, StoreError> {
        todo!("WorkStore implementation pending")
    }
}

#[async_trait]
impl UsageStore for PostgresStore {
    async fn record_usage(
        &self,
        _user_role: &str,
        _model: &str,
        _input: u32,
        _output: u32,
    ) -> Result<(), StoreError> {
        todo!("UsageStore implementation pending")
    }
}

#[async_trait]
impl OutboxStore for PostgresStore {
    async fn enqueue_outbox(&self, _entry: &crate::OutboxEntry) -> Result<(), StoreError> {
        todo!("OutboxStore implementation pending")
    }
}

#[async_trait]
impl WebSessionStore for PostgresStore {
    async fn create_web_session(
        &self,
        _token_hash: &[u8],
        _expires_at: &str,
    ) -> Result<(), StoreError> {
        todo!("WebSessionStore implementation pending")
    }
}

#[async_trait]
impl McpClientStore for PostgresStore {
    async fn update_mcp_status(
        &self,
        _name: &str,
        _status: &str,
    ) -> Result<(), StoreError> {
        todo!("McpClientStore implementation pending")
    }
}

#[async_trait]
impl ToolOverrideStore for PostgresStore {
    async fn set_tool_override(
        &self,
        _override: &crate::ToolOverride,
    ) -> Result<(), StoreError> {
        todo!("ToolOverrideStore implementation pending")
    }
}

#[async_trait]
impl ProjectAllowStore for PostgresStore {
    async fn allow_project_tool(
        &self,
        _project_id: u64,
        _tool_name: &str,
        _user_role: &str,
    ) -> Result<(), StoreError> {
        todo!("ProjectAllowStore implementation pending")
    }
}

#[async_trait]
impl PushStore for PostgresStore {
    async fn subscribe_push(&self, _sub: &crate::NewPushSubscription) -> Result<(), StoreError> {
        todo!("PushStore implementation pending")
    }
}

#[async_trait]
impl ConfirmLogStore for PostgresStore {
    async fn log_confirm(&self, _session: SessionId, _confirm_id: &str) -> Result<(), StoreError> {
        todo!("ConfirmLogStore implementation pending")
    }
}

#[async_trait]
impl super::super::super::traits::traits::Store for PostgresStore {
    async fn compact(
        &self,
        _session: SessionId,
        _llm: &dyn LlmProvider,
        _config: &Config,
    ) -> Result<(), StoreError> {
        info!("PostgreSQL compaction not yet implemented");
        Ok(()) // Placeholder
    }
}
