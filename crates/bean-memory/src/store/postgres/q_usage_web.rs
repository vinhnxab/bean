//! Lịch sử dùng token (`usage`) + phiên đăng nhập web (`web_sessions`). Mirror của sqlite/q_usage_web.rs.
//!
//! Khác sqlite: PG gộp 3 bảng (usage, usage_by_role, usage_by_model) thành 1 bảng
//! với sentinel 'default' — hàng tổng là ('default','default'), hàng theo role có
//! model='default', hàng theo model có user_role='default'. Nhờ vậy mỗi lượt đọc
//! phải lọc đúng sentinel để không đếm trùng (usage(day) đếm cả hàng by_role/by_model
//! nếu thiếu điều kiện). UNIQUE (user_role, model, created_at) trong migration cho
//! phép ON CONFLICT cộng dồn thay vì DO NOTHING (mất token gọi lần 2 trong ngày).

use async_trait::async_trait;
use sqlx::Row;

use super::PostgresStore;
use crate::store::{StoreError, WebSessionInfo};
use crate::traits::traits::*;
use bean_types::Usage;

/// Cộng dồn một hàng usage cho (role, model, day) — dùng chung cho cả 3 hàm add_*.
async fn add_usage_row(
    pool: &sqlx::PgPool,
    role: &str,
    model: &str,
    day: &str,
    usage: Usage,
) -> Result<(), StoreError> {
    sqlx::query(
        r#"INSERT INTO usage (user_role, model, input_tokens, output_tokens, created_at)
           VALUES ($1, $2, $3, $4, $5)
           ON CONFLICT (user_role, model, created_at) DO UPDATE
           SET input_tokens = usage.input_tokens + EXCLUDED.input_tokens,
               output_tokens = usage.output_tokens + EXCLUDED.output_tokens"#,
    )
    .bind(role)
    .bind(model)
    .bind(usage.input_tokens as i64)
    .bind(usage.output_tokens as i64)
    .bind(day)
    .execute(pool)
    .await?;
    Ok(())
}

/// Đọc tổng (input, output) của đúng một hàng (role, model, day); chưa có ⇒ default.
async fn read_usage_row(
    pool: &sqlx::PgPool,
    role: &str,
    model: &str,
    day: &str,
) -> Result<Usage, StoreError> {
    let result = sqlx::query(
        // PG: SUM(bigint) trả NUMERIC — cast về bigint để decode i64 như sqlite.
        r#"SELECT COALESCE(SUM(input_tokens), 0)::bigint as input_total,
                  COALESCE(SUM(output_tokens), 0)::bigint as output_total
           FROM usage
           WHERE user_role = $1 AND model = $2 AND created_at = $3"#,
    )
    .bind(role)
    .bind(model)
    .bind(day)
    .fetch_optional(pool)
    .await?;

    Ok(result
        .map(|row| Usage {
            input_tokens: row.get::<i64, _>("input_total") as u32,
            output_tokens: row.get::<i64, _>("output_total") as u32,
        })
        .unwrap_or_default())
}

#[async_trait]
impl UsageStore for PostgresStore {
    async fn add_usage(&self, day: &str, usage: Usage) -> Result<(), StoreError> {
        // Hàng tổng: sentinel ('default', 'default') — cộng dồn khi đã có ngày đó.
        add_usage_row(&self.pool, "default", "default", day, usage).await
    }

    async fn usage(&self, day: &str) -> Result<Usage, StoreError> {
        // CHỈ đọc hàng sentinel — thiếu điều kiện là SUM cả hàng by_role/by_model (đếm 3 lần).
        read_usage_row(&self.pool, "default", "default", day).await
    }

    async fn add_usage_by_role(
        &self,
        day: &str,
        role: &str,
        usage: Usage,
    ) -> Result<(), StoreError> {
        add_usage_row(&self.pool, role, "default", day, usage).await
    }

    async fn usage_by_role(&self, day: &str, role: &str) -> Result<Usage, StoreError> {
        read_usage_row(&self.pool, role, "default", day).await
    }

    async fn add_usage_by_model(
        &self,
        day: &str,
        model: &str,
        usage: Usage,
    ) -> Result<(), StoreError> {
        add_usage_row(&self.pool, "default", model, day, usage).await
    }

    async fn usage_by_model(&self, day: &str, model: &str) -> Result<Usage, StoreError> {
        read_usage_row(&self.pool, "default", model, day).await
    }
}

#[async_trait]
impl WebSessionStore for PostgresStore {
    async fn create_web_session(
        &self,
        token_hash: Vec<u8>,
        user_id: &str,
        created_at: &str,
        expires_at: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO web_sessions (token_hash, user_id, created_at, expires_at, last_seen) \
             VALUES ($1, $2, $3, $4, $3)",
        )
        .bind(token_hash)
        .bind(user_id)
        .bind(created_at)
        .bind(expires_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn get_web_session(
        &self,
        token_hash: &[u8],
        now: &str,
    ) -> Result<Option<WebSessionInfo>, StoreError> {
        sqlx::query(
            "SELECT user_id, created_at, expires_at FROM web_sessions \
             WHERE token_hash = $1 AND expires_at > $2",
        )
        .bind(token_hash)
        .bind(now)
        .map(|row: sqlx::postgres::PgRow| {
            Ok(WebSessionInfo {
                user_id: row.get("user_id"),
                created_at: row.get("created_at"),
                expires_at: row.get("expires_at"),
            })
        })
        .fetch_optional(&self.pool)
        .await?
        .transpose()
    }

    async fn touch_web_session(&self, token_hash: &[u8], now: &str) -> Result<bool, StoreError> {
        let result = sqlx::query("UPDATE web_sessions SET last_seen = $2 WHERE token_hash = $1")
            .bind(token_hash)
            .bind(now)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    async fn delete_web_session(&self, token_hash: &[u8]) -> Result<bool, StoreError> {
        let result = sqlx::query("DELETE FROM web_sessions WHERE token_hash = $1")
            .bind(token_hash)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    async fn delete_all_web_sessions(&self) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM web_sessions")
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
