//! Tác vụ định kỳ (`scheduled_tasks`) — nguồn của scheduler (mục 14). Mirror ngữ
//! nghĩa của `sqlite/q_task.rs`: cùng tập cột SELECT, cùng khoá lạc quan khi claim
//! (`next_run = expected`), cùng luật `last_status` chặn task đang chạy.
//! sqlx 0.9 từ chối SQL động lúc compile (`SqlSafeStr`) nên mọi câu là literal —
//! phần biến (now, limit, id) đều qua bind.

use async_trait::async_trait;
use sqlx::Row;
use sqlx::postgres::PgRow;

use super::PostgresStore;
use crate::store::shared::{now_rfc3339, pg_limit};
use crate::store::types::{NewScheduledTask, ScheduledTask, StoreError};
use crate::traits::traits::*;
use bean_types::SessionId;

// ---------------------------------------------------------------------------
// Helper dùng chung (q_session.rs `list_tasks` cũng gọi qua `list_all`)
// ---------------------------------------------------------------------------

/// id `u64` của trait → BIGINT của PG; chặn tràn với lỗi đọc được.
fn id_to_sql(id: u64) -> Result<i64, StoreError> {
    i64::try_from(id).map_err(|_| StoreError::Internal("scheduled task id vượt giới hạn".into()))
}

/// Map một hàng `scheduled_tasks` → [`ScheduledTask`]. `allowed_tools` là JSONB:
/// đọc qua `serde_json::Value` rồi deserialize; JSON sai là dữ liệu hỏng → lỗi
/// (không nuốt im lặng — task mất allowed_tools sẽ tự từ chối tool Confirm, khó truy vết).
fn task_from_row(row: &PgRow) -> Result<ScheduledTask, StoreError> {
    let allowed_tools_json: serde_json::Value = row.get("allowed_tools");
    let allowed_tools: Vec<String> =
        serde_json::from_value(allowed_tools_json).map_err(|error| {
            StoreError::Internal(format!("allowed_tools không phải JSON array: {error}"))
        })?;
    let id: i64 = row.get("id");
    let id = u64::try_from(id).map_err(|_| StoreError::Internal("scheduled task id âm".into()))?;
    let session_id: Option<i64> = row.get("session_id");
    let last_run_at: Option<String> = row.get("last_run_at");
    Ok(ScheduledTask {
        id,
        cron: row.get("cron"),
        prompt: row.get("prompt"),
        session_id: session_id.map(SessionId::new),
        channel: row.get("channel"),
        chat_id: row.get("chat_id"),
        allowed_tools,
        next_run: row.get("next_run"),
        enabled: row.get::<i32, _>("enabled") != 0,
        created_at: row.get("created_at"),
        last_run_at: last_run_at.filter(|value| !value.is_empty()),
        last_status: row.get("last_status"),
    })
}

/// sqlx 0.9 yêu cầu SQL là literal tĩnh (`SqlSafeStr`) nên định nghĩa sẵn từng câu
/// đầy đủ (không ghép runtime) — cột giống sqlite `task_select`.
macro_rules! task_select {
    ($suffix:expr) => {
        concat!(
            "SELECT id, cron, prompt, session_id, channel, chat_id, allowed_tools, \
             next_run, enabled, created_at, last_run_at, last_status \
             FROM scheduled_tasks ",
            $suffix
        )
    };
}

/// Liệt kê toàn bộ task (SessionStore::list_tasks) — mirror sqlite `list_tasks`.
pub(super) async fn list_all(pool: &bean_db::DbPool) -> Result<Vec<ScheduledTask>, StoreError> {
    let rows = sqlx::query(task_select!("ORDER BY id DESC"))
        .fetch_all(pool)
        .await?;
    rows.iter().map(task_from_row).collect()
}

#[async_trait]
impl TaskStore for PostgresStore {
    async fn list_tasks_for_session(
        &self,
        session: SessionId,
    ) -> Result<Vec<ScheduledTask>, StoreError> {
        let rows = sqlx::query(task_select!("WHERE session_id = $1 ORDER BY id DESC"))
            .bind(session.get())
            .fetch_all(&self.pool)
            .await?;
        rows.iter().map(task_from_row).collect()
    }

    async fn create_task(&self, task: NewScheduledTask) -> Result<ScheduledTask, StoreError> {
        let allowed_tools_json = serde_json::to_value(&task.allowed_tools).map_err(|error| {
            StoreError::Internal(format!("serialize allowed_tools thất bại: {error}"))
        })?;
        let created_at = now_rfc3339();
        // Khớp sqlite: trạng thái khởi tạo phản ánh cờ enabled.
        let last_status = if task.enabled { "pending" } else { "disabled" };
        let row = sqlx::query(
            "INSERT INTO scheduled_tasks \
               (cron, prompt, session_id, channel, chat_id, allowed_tools, next_run, enabled, \
                created_at, last_run_at, last_status) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NULL, $10) \
             RETURNING id",
        )
        .bind(&task.cron)
        .bind(&task.prompt)
        .bind(task.session_id.map(|session| session.get()))
        .bind(&task.channel)
        .bind(&task.chat_id)
        .bind(allowed_tools_json)
        .bind(&task.next_run)
        .bind(i32::from(task.enabled))
        .bind(&created_at)
        .bind(last_status)
        .fetch_one(&self.pool)
        .await?;
        let id: i64 = row.get("id");
        let id =
            u64::try_from(id).map_err(|_| StoreError::Internal("scheduled task id âm".into()))?;
        Ok(ScheduledTask {
            id,
            cron: task.cron,
            prompt: task.prompt,
            session_id: task.session_id,
            channel: task.channel,
            chat_id: task.chat_id,
            allowed_tools: task.allowed_tools,
            next_run: task.next_run,
            enabled: task.enabled,
            created_at,
            last_run_at: None,
            last_status: last_status.into(),
        })
    }

    async fn set_task_enabled(
        &self,
        id: u64,
        enabled: bool,
    ) -> Result<Option<ScheduledTask>, StoreError> {
        let id_i64 = id_to_sql(id)?;
        // Khớp sqlite: tắt task đánh dấu 'disabled'; bật lại chỉ nhả 'pending' khi
        // đang 'disabled' (không ghi đè trạng thái chạy dở khác).
        let changed = sqlx::query(
            "UPDATE scheduled_tasks \
                SET enabled = $2, \
                    last_status = CASE \
                        WHEN $2 = 0 THEN 'disabled' \
                        WHEN last_status = 'disabled' THEN 'pending' \
                        ELSE last_status \
                    END \
              WHERE id = $1",
        )
        .bind(id_i64)
        .bind(i32::from(enabled))
        .execute(&self.pool)
        .await?
        .rows_affected();
        if changed == 0 {
            return Ok(None);
        }
        let row = sqlx::query(task_select!("WHERE id = $1"))
            .bind(id_i64)
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| task_from_row(&row)).transpose()
    }

    async fn delete_task_for_session(
        &self,
        id: u64,
        session: SessionId,
    ) -> Result<bool, StoreError> {
        let id_i64 = id_to_sql(id)?;
        // Chỉ xoá task thuộc đúng phiên — API phía web gọi với session của caller,
        // khớp sqlite để không xoá chéo task của phiên khác.
        let changed = sqlx::query("DELETE FROM scheduled_tasks WHERE id = $1 AND session_id = $2")
            .bind(id_i64)
            .bind(session.get())
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok(changed > 0)
    }

    async fn delete_task(&self, id: u64) -> Result<bool, StoreError> {
        let id_i64 = id_to_sql(id)?;
        let changed = sqlx::query("DELETE FROM scheduled_tasks WHERE id = $1")
            .bind(id_i64)
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok(changed > 0)
    }

    async fn due_tasks(&self, now: &str, limit: usize) -> Result<Vec<ScheduledTask>, StoreError> {
        // Khớp sqlite: task đang 'running' (claim chưa xong) không claim lại.
        let rows = sqlx::query(task_select!(
            "WHERE enabled = 1 AND last_status != 'running' AND next_run <= $1 \
             ORDER BY next_run, id LIMIT $2"
        ))
        .bind(now)
        .bind(pg_limit(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(task_from_row).collect()
    }

    async fn claim_task(
        &self,
        id: u64,
        expected_next_run: &str,
        next_run: &str,
        last_run_at: &str,
        status: &str,
    ) -> Result<Option<ScheduledTask>, StoreError> {
        let id_i64 = id_to_sql(id)?;
        // Khoá lạc quan (khớp sqlite): chỉ claim khi next_run vẫn bằng giá trị đã
        // thấy — hai worker tick trễ không chạy đè task đã bị claim trước đó.
        let changed = sqlx::query(
            "UPDATE scheduled_tasks \
                SET next_run = $2, last_run_at = $3, last_status = $4 \
              WHERE id = $1 AND enabled = 1 AND next_run = $5",
        )
        .bind(id_i64)
        .bind(next_run)
        .bind(last_run_at)
        .bind(status)
        .bind(expected_next_run)
        .execute(&self.pool)
        .await?
        .rows_affected();
        if changed == 0 {
            return Ok(None);
        }
        let row = sqlx::query(task_select!("WHERE id = $1"))
            .bind(id_i64)
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| task_from_row(&row)).transpose()
    }

    async fn set_task_status(&self, id: u64, status: &str) -> Result<bool, StoreError> {
        // Khớp sqlite: chỉ đổi last_status (last_run_at do claim_task đặt).
        let changed = sqlx::query("UPDATE scheduled_tasks SET last_status = $2 WHERE id = $1")
            .bind(id_to_sql(id)?)
            .bind(status)
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok(changed > 0)
    }
}
