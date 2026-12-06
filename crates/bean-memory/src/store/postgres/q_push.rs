//! Subscription Web Push (VAPID) — bảng `push_subscriptions`. Mirror của sqlite/q_push.rs.
//!
//! Endpoint là khoá chính: một trình duyệt chỉ có một subscription cho một
//! origin + service worker, đăng ký lại là cập nhật key (UPSERT). Số lần gửi
//! lỗi là trạng thái của **server**, nên UPSERT không đụng tới nó.

use async_trait::async_trait;
use sqlx::Row;

use super::PostgresStore;
use crate::store::{NewPushSubscription, PushSubscription, StoreError};
use crate::traits::traits::*;

#[async_trait]
impl PushStore for PostgresStore {
    async fn upsert_push_subscription(&self, sub: &NewPushSubscription) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO push_subscriptions (endpoint, p256dh, auth, user_agent, created_at) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (endpoint) DO UPDATE SET \
               p256dh = EXCLUDED.p256dh, auth = EXCLUDED.auth, user_agent = EXCLUDED.user_agent",
        )
        .bind(&sub.endpoint)
        .bind(&sub.p256dh)
        .bind(&sub.auth)
        .bind(&sub.user_agent)
        .bind(&sub.created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn list_push_subscriptions(&self) -> Result<Vec<PushSubscription>, StoreError> {
        let rows = sqlx::query(
            "SELECT endpoint, p256dh, auth, user_agent, created_at, failure_count \
             FROM push_subscriptions ORDER BY created_at, endpoint",
        )
        .map(|row: sqlx::postgres::PgRow| {
            Ok(PushSubscription {
                endpoint: row.get("endpoint"),
                p256dh: row.get("p256dh"),
                auth: row.get("auth"),
                user_agent: row.get("user_agent"),
                created_at: row.get("created_at"),
                failure_count: row.get::<i64, _>("failure_count").clamp(0, u32::MAX as i64) as u32,
            })
        })
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().collect()
    }

    async fn delete_push_subscription(&self, endpoint: &str) -> Result<bool, StoreError> {
        let result = sqlx::query("DELETE FROM push_subscriptions WHERE endpoint = $1")
            .bind(endpoint)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    async fn record_push_outcome(&self, endpoint: &str, ok: bool) -> Result<(), StoreError> {
        // Gửi thành công reset số lỗi; thất bại cộng dồn (trần u32 để không tràn khi
        // subscription hỏng dai dẳng mà chưa bị xoá).
        sqlx::query(
            "UPDATE push_subscriptions \
             SET failure_count = CASE WHEN $2 THEN 0 ELSE LEAST(failure_count + 1, 4294967295) END \
             WHERE endpoint = $1",
        )
        .bind(endpoint)
        .bind(ok)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
