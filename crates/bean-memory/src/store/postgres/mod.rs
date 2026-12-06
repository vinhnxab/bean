//! PostgreSQL implementation of Store trait
//!
//! Chuyển từ SQLite blocking API sang PostgreSQL async API (sqlx).
//! Mỗi trait method là async, không cần worker thread riêng.

use async_trait::async_trait;
use bean_db::DbPool;
use bean_llm::LlmProvider;
use bean_types::{Config, Message, SessionId, Usage};
use sqlx::Row;
use tracing::info;

use crate::traits::traits::*;
use crate::store::{
    ConfirmLogEntry, McpClientInfo, MemoryRecord, MemorySearchHit, MessageRecord, NewPushSubscription,
    NewScheduledTask, NewWorkNote, NewWorkProject, NewWorkTask, OutboxEntry, PushSubscription,
    ScheduledTask, SessionInfo, SessionSummary, StoreError, StoredMessage, WebSessionInfo,
    WorkNote, WorkProject, WorkTask, WorkTaskFilter, WorkTaskUpdate,
};

pub struct PostgresStore {
    pool: DbPool,
}

impl PostgresStore {
    pub fn new(pool: DbPool) -> Self {
        Self { pool }
    }
}

// ============================================================================
// SESSION STORE
// ============================================================================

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
        self.ensure_session_for_user(channel, chat_id, "", title).await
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
        _user_id: &str,
        title: &str,
    ) -> Result<SessionId, StoreError> {
        sqlx::query(
            "UPDATE sessions SET archived = 1 WHERE channel = $1 AND chat_id = $2 AND archived = 0",
        )
        .bind(channel)
        .bind(chat_id)
        .execute(&self.pool)
        .await?;

        let result = sqlx::query(
            r#"INSERT INTO sessions (channel, chat_id, title, archived, summary, created_at, updated_at)
               VALUES ($1, $2, $3, 0, '', NOW()::text, NOW()::text)
               RETURNING id"#,
        )
        .bind(channel)
        .bind(chat_id)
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
        let result = sqlx::query(
            "SELECT id, title, archived, summary, created_at, updated_at FROM sessions WHERE id = $1",
        )
        .bind(session.get())
        .fetch_optional(&self.pool)
        .await?;

        Ok(result.map(|row| SessionSummary {
            id: SessionId::new(row.get("id")),
            channel: row.get("channel"),
            chat_id: row.get("chat_id"),
            user_id: "".to_string(), // TODO M32-cont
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
        Ok(vec![])
    }

    async fn list_sessions(
        &self,
        _user_id: &str,
        _query: Option<&str>,
        archived: Option<bool>,
        limit: usize,
    ) -> Result<Vec<SessionSummary>, StoreError> {
        let query_str = if archived.is_some() {
            r#"SELECT id, title, archived, summary, created_at, updated_at
               FROM sessions WHERE archived = $1
               ORDER BY updated_at DESC LIMIT $2"#
        } else {
            r#"SELECT id, title, archived, summary, created_at, updated_at
               FROM sessions ORDER BY updated_at DESC LIMIT $1"#
        };

        let rows = if let Some(is_archived) = archived {
            sqlx::query(query_str)
                .bind(if is_archived { 1 } else { 0 })
                .bind(limit as i64)
                .fetch_all(&self.pool)
                .await?
        } else {
            sqlx::query(query_str)
                .bind(limit as i64)
                .fetch_all(&self.pool)
                .await?
        };

        let summaries = rows
            .into_iter()
            .map(|row| SessionSummary {
                id: SessionId::new(row.get("id")),
                channel: row.get("channel"),
                chat_id: row.get("chat_id"),
                user_id: "".to_string(), // TODO M32-cont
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
        _user_id: &str,
        title: Option<&str>,
        archived: Option<bool>,
    ) -> Result<bool, StoreError> {
        let mut changed = false;

        if let Some(new_title) = title {
            sqlx::query("UPDATE sessions SET title = $1, updated_at = NOW()::text WHERE id = $2")
                .bind(new_title)
                .bind(session.get())
                .execute(&self.pool)
                .await?;
            changed = true;
        }

        if let Some(is_archived) = archived {
            sqlx::query(
                "UPDATE sessions SET archived = $1, updated_at = NOW()::text WHERE id = $2",
            )
            .bind(if is_archived { 1 } else { 0 })
            .bind(session.get())
            .execute(&self.pool)
            .await?;
            changed = true;
        }

        Ok(changed)
    }

    async fn delete_session(&self, session: SessionId, _user_id: &str) -> Result<bool, StoreError> {
        let rows = sqlx::query("DELETE FROM sessions WHERE id = $1")
            .bind(session.get())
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

        Ok(result.map(|row| row.get("summary")))
    }
}

// ============================================================================
// MESSAGE STORE
// ============================================================================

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

        let text_for_search = msg.text.as_deref().unwrap_or("");

        let seq_result = sqlx::query(
            "SELECT COALESCE(MAX(seq), 0) + 1 as next_seq FROM messages WHERE session_id = $1",
        )
        .bind(session.get())
        .fetch_one(&self.pool)
        .await?;
        let seq: i64 = seq_result.get("next_seq");

        let result = sqlx::query(
            r#"INSERT INTO messages (session_id, seq, role, content_json, text_for_search, created_at)
               VALUES ($1, $2, $3, $4, $5, NOW()::text)
               RETURNING id"#,
        )
        .bind(session.get())
        .bind(seq)
        .bind(role_str)
        .bind(content_json)
        .bind(text_for_search)
        .fetch_one(&self.pool)
        .await?;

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
            .bind(limit as i64)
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
            .bind(limit as i64)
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
        let result =
            sqlx::query("SELECT COUNT(*) as cnt FROM messages WHERE session_id = $1")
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
            .bind(limit as i64)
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
            .bind(limit as i64)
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
            .bind(limit as i64)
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
            .bind(limit as i64)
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

// ============================================================================
// MEMORY STORE
// ============================================================================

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
            .bind(limit as i64)
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                "SELECT id, text, tags, created_at FROM memories ORDER BY created_at DESC LIMIT $1",
            )
            .bind(limit as i64)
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

// ============================================================================
// TASK STORE - Stubs
// ============================================================================

#[async_trait]
impl TaskStore for PostgresStore {
    async fn list_tasks_for_session(
        &self,
        _session: SessionId,
    ) -> Result<Vec<ScheduledTask>, StoreError> {
        Ok(vec![])
    }

    async fn create_task(&self, _task: NewScheduledTask) -> Result<ScheduledTask, StoreError> {
        Err(StoreError::Internal("Not implemented".into()))
    }

    async fn set_task_enabled(
        &self,
        _id: u64,
        _enabled: bool,
    ) -> Result<Option<ScheduledTask>, StoreError> {
        Ok(None)
    }

    async fn delete_task_for_session(
        &self,
        _id: u64,
        _session: SessionId,
    ) -> Result<bool, StoreError> {
        Ok(false)
    }

    async fn delete_task(&self, _id: u64) -> Result<bool, StoreError> {
        Ok(false)
    }

    async fn due_tasks(&self, _now: &str, _limit: usize) -> Result<Vec<ScheduledTask>, StoreError> {
        Ok(vec![])
    }

    async fn claim_task(
        &self,
        _id: u64,
        _expected_next_run: &str,
        _next_run: &str,
        _last_run_at: &str,
        _status: &str,
    ) -> Result<Option<ScheduledTask>, StoreError> {
        Ok(None)
    }

    async fn set_task_status(&self, _id: u64, _status: &str) -> Result<bool, StoreError> {
        Ok(false)
    }
}

// ============================================================================
// WORK STORE - Stubs
// ============================================================================

#[async_trait]
impl WorkStore for PostgresStore {
    async fn list_projects(&self) -> Result<Vec<WorkProject>, StoreError> {
        Ok(vec![])
    }

    async fn create_project(&self, _project: NewWorkProject) -> Result<WorkProject, StoreError> {
        Err(StoreError::Internal("Not implemented".into()))
    }

    async fn set_project_status(
        &self,
        _id: u64,
        _status: &str,
    ) -> Result<Option<WorkProject>, StoreError> {
        Ok(None)
    }

    async fn list_work_tasks(&self, _filter: WorkTaskFilter) -> Result<Vec<WorkTask>, StoreError> {
        Ok(vec![])
    }

    async fn create_work_task(&self, _task: NewWorkTask) -> Result<WorkTask, StoreError> {
        Err(StoreError::Internal("Not implemented".into()))
    }

    async fn update_work_task(
        &self,
        _id: u64,
        _update: WorkTaskUpdate,
    ) -> Result<Option<WorkTask>, StoreError> {
        Ok(None)
    }

    async fn delete_work_task(&self, _id: u64) -> Result<bool, StoreError> {
        Ok(false)
    }

    async fn add_work_note(&self, _note: NewWorkNote) -> Result<WorkNote, StoreError> {
        Err(StoreError::Internal("Not implemented".into()))
    }

    async fn list_work_notes(&self, _task_id: u64) -> Result<Vec<WorkNote>, StoreError> {
        Ok(vec![])
    }

    async fn open_work_tasks(&self, _limit: usize) -> Result<Vec<WorkTask>, StoreError> {
        Ok(vec![])
    }
}

// ============================================================================
// Other Trait Stubs
// ============================================================================

#[async_trait]
impl UsageStore for PostgresStore {
    async fn add_usage(&self, day: &str, usage: Usage) -> Result<(), StoreError> {
        sqlx::query(
            r#"INSERT INTO usage (user_role, model, input_tokens, output_tokens, created_at)
               VALUES ('default', 'default', $1, $2, $3)
               ON CONFLICT DO NOTHING"#,
        )
        .bind(usage.input_tokens as i64)
        .bind(usage.output_tokens as i64)
        .bind(day)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn usage(&self, day: &str) -> Result<Usage, StoreError> {
        let result = sqlx::query(
            r#"SELECT COALESCE(SUM(input_tokens), 0) as input_total,
                      COALESCE(SUM(output_tokens), 0) as output_total
               FROM usage
               WHERE created_at = $1"#,
        )
        .bind(day)
        .fetch_optional(&self.pool)
        .await?;

        Ok(result.map(|row| {
            Usage {
                input_tokens: row.get::<i64, _>("input_total") as u32,
                output_tokens: row.get::<i64, _>("output_total") as u32,
            }
        }).unwrap_or_default())
    }

    async fn add_usage_by_role(
        &self,
        day: &str,
        role: &str,
        usage: Usage,
    ) -> Result<(), StoreError> {
        sqlx::query(
            r#"INSERT INTO usage (user_role, model, input_tokens, output_tokens, created_at)
               VALUES ($1, 'default', $2, $3, $4)
               ON CONFLICT (user_role, model, created_at) DO UPDATE
               SET input_tokens = input_tokens + EXCLUDED.input_tokens,
                   output_tokens = output_tokens + EXCLUDED.output_tokens"#,
        )
        .bind(role)
        .bind(usage.input_tokens as i64)
        .bind(usage.output_tokens as i64)
        .bind(day)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn usage_by_role(&self, day: &str, role: &str) -> Result<Usage, StoreError> {
        let result = sqlx::query(
            r#"SELECT COALESCE(SUM(input_tokens), 0) as input_total,
                      COALESCE(SUM(output_tokens), 0) as output_total
               FROM usage
               WHERE user_role = $1 AND created_at = $2"#,
        )
        .bind(role)
        .bind(day)
        .fetch_optional(&self.pool)
        .await?;

        Ok(result.map(|row| {
            Usage {
                input_tokens: row.get::<i64, _>("input_total") as u32,
                output_tokens: row.get::<i64, _>("output_total") as u32,
            }
        }).unwrap_or_default())
    }

    async fn add_usage_by_model(&self, day: &str, model: &str, usage: Usage) -> Result<(), StoreError> {
        sqlx::query(
            r#"INSERT INTO usage (user_role, model, input_tokens, output_tokens, created_at)
               VALUES ('default', $1, $2, $3, $4)
               ON CONFLICT (user_role, model, created_at) DO UPDATE
               SET input_tokens = input_tokens + EXCLUDED.input_tokens,
                   output_tokens = output_tokens + EXCLUDED.output_tokens"#,
        )
        .bind(model)
        .bind(usage.input_tokens as i64)
        .bind(usage.output_tokens as i64)
        .bind(day)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn usage_by_model(&self, day: &str, model: &str) -> Result<Usage, StoreError> {
        let result = sqlx::query(
            r#"SELECT COALESCE(SUM(input_tokens), 0) as input_total,
                      COALESCE(SUM(output_tokens), 0) as output_total
               FROM usage
               WHERE model = $1 AND created_at = $2"#,
        )
        .bind(model)
        .bind(day)
        .fetch_optional(&self.pool)
        .await?;

        Ok(result.map(|row| {
            Usage {
                input_tokens: row.get::<i64, _>("input_total") as u32,
                output_tokens: row.get::<i64, _>("output_total") as u32,
            }
        }).unwrap_or_default())
    }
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
            .map_err(|e| StoreError::Internal(format!("JSON error: {}", e)))?;

        let result = sqlx::query(
            r#"INSERT INTO outbox (channel, chat_id, payload_json, attempts, created_at)
               VALUES ($1, $2, $3, 0, NOW()::text)
               RETURNING id"#,
        )
        .bind(channel)
        .bind(chat_id)
        .bind(payload_json)
        .fetch_one(&self.pool)
        .await?;

        let id: i64 = result.get("id");
        Ok(id as u64)
    }

    async fn due_outbox(&self, _now: &str, _limit: usize) -> Result<Vec<OutboxEntry>, StoreError> {
        // TODO: Cần UPDATE schema thêm next_attempt_at, last_error columns
        // Đây là stub trả empty list tạm thời
        Ok(vec![])
    }

    async fn complete_outbox(&self, id: u64) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM outbox WHERE id = $1")
            .bind(id as i64)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn retry_outbox(
        &self,
        id: u64,
        _next_attempt_at: &str,
        _last_error: &str,
    ) -> Result<(), StoreError> {
        sqlx::query("UPDATE outbox SET attempts = attempts + 1 WHERE id = $1")
            .bind(id as i64)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

#[async_trait]
impl WebSessionStore for PostgresStore {
    async fn create_web_session(
        &self,
        _token_hash: Vec<u8>,
        _user_id: &str,
        _created_at: &str,
        _expires_at: &str,
    ) -> Result<(), StoreError> {
        Ok(())
    }

    async fn get_web_session(
        &self,
        _token_hash: &[u8],
        _now: &str,
    ) -> Result<Option<WebSessionInfo>, StoreError> {
        Ok(None)
    }

    async fn touch_web_session(
        &self,
        _token_hash: &[u8],
        _now: &str,
    ) -> Result<bool, StoreError> {
        Ok(false)
    }

    async fn delete_web_session(&self, _token_hash: &[u8]) -> Result<bool, StoreError> {
        Ok(false)
    }

    async fn delete_all_web_sessions(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

#[async_trait]
impl McpClientStore for PostgresStore {
    async fn create_mcp_client(
        &self,
        _token_hash: &str,
        _name: &str,
        _role: &str,
        _created_at: &str,
        _expires_at: &str,
    ) -> Result<(), StoreError> {
        Ok(())
    }

    async fn get_mcp_client(
        &self,
        _token_hash: &str,
        _now: &str,
    ) -> Result<Option<McpClientInfo>, StoreError> {
        Ok(None)
    }

    async fn list_mcp_clients(&self) -> Result<Vec<McpClientInfo>, StoreError> {
        Ok(vec![])
    }

    async fn delete_mcp_client(&self, _token_hash: &str) -> Result<bool, StoreError> {
        Ok(false)
    }
}

#[async_trait]
impl ToolOverrideStore for PostgresStore {
    async fn set_tool_enabled(
        &self,
        _name: &str,
        _enabled: bool,
        _updated_by: &str,
    ) -> Result<(), StoreError> {
        Ok(())
    }

    async fn tool_overrides(&self) -> Result<Vec<crate::ToolOverride>, StoreError> {
        Ok(vec![])
    }
}

#[async_trait]
impl ProjectAllowStore for PostgresStore {
    async fn allow_tool_for_project(
        &self,
        _project: &str,
        _tool: &str,
        _created_by: &str,
    ) -> Result<(), StoreError> {
        Ok(())
    }

    async fn project_tool_allowed(&self, _project: &str, _tool: &str) -> Result<bool, StoreError> {
        Ok(true)
    }

    async fn project_tool_allows(&self) -> Result<Vec<crate::ProjectToolAllow>, StoreError> {
        Ok(vec![])
    }

    async fn revoke_project_tool_allow(
        &self,
        _project: &str,
        _tool: &str,
    ) -> Result<bool, StoreError> {
        Ok(false)
    }
}

#[async_trait]
impl PushStore for PostgresStore {
    async fn upsert_push_subscription(&self, _sub: &NewPushSubscription) -> Result<(), StoreError> {
        Ok(())
    }

    async fn list_push_subscriptions(&self) -> Result<Vec<PushSubscription>, StoreError> {
        Ok(vec![])
    }

    async fn delete_push_subscription(&self, _endpoint: &str) -> Result<bool, StoreError> {
        Ok(false)
    }

    async fn record_push_outcome(&self, _endpoint: &str, _ok: bool) -> Result<(), StoreError> {
        Ok(())
    }
}

#[async_trait]
impl ConfirmLogStore for PostgresStore {
    async fn record_confirm(&self, _entry: &ConfirmLogEntry) -> Result<(), StoreError> {
        Ok(())
    }

    async fn list_session_confirms(
        &self,
        _session_id: SessionId,
    ) -> Result<Vec<ConfirmLogEntry>, StoreError> {
        Ok(vec![])
    }
}

#[async_trait]
impl crate::store::Store for PostgresStore {
    async fn compact(
        &self,
        _session: SessionId,
        _llm: &dyn LlmProvider,
        _config: &Config,
    ) -> Result<(), StoreError> {
        info!("Store::compact not yet implemented");
        Ok(())
    }
}
