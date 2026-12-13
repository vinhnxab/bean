//! Sổ tài khoản mạng xã hội — bảng `social_accounts` và `social_posts` (M37,
//! domain marketing).
//!
//! Token truy cập **không** nằm trong bảng: `credential_env` là tên biến trong
//! `secrets.env` (M29). Nhờ vậy mọi truy vấn đọc trả bản ghi an toàn để hiển
//! thị — tầng REST vẫn chịu trách nhiệm không trả giá trị token về client.
//!
//! sqlx 0.9 từ chối SQL động lúc compile (`SqlSafeStr`) nên mọi câu là literal:
//! `update_social_account` đọc hàng hiện tại, áp patch trong bộ nhớ rồi ghi đè
//! đủ cột — hai truy vấn nhưng không ghép chuỗi SQL.
//! Các method hàng đợi `social_posts` được thêm vào cùng impl `SocialStore`
//! này vì Rust không cho tách impl trait ra nhiều file (E0119).

use async_trait::async_trait;
use sqlx::Row;
use sqlx::postgres::PgRow;

use super::PostgresStore;
use crate::store::shared::now_rfc3339;
use crate::store::{
    NewSocialAccount, NewSocialPost, SocialAccount, SocialAccountPatch, SocialPost,
    SocialPostStatus, StoreError, canonical_utc,
};
use crate::traits::traits::*;

/// sqlx 0.9 yêu cầu SQL là literal tĩnh (`SqlSafeStr`) — định nghĩa sẵn từng câu,
/// phần biến (now, id) đều qua bind.
macro_rules! social_select {
    ($suffix:expr) => {
        concat!(
            "SELECT id, platform, label, handle, credential_env, endpoint, notes, \
             enabled, created_at, updated_at FROM social_accounts ",
            $suffix
        )
    };
}

/// sqlx 0.9 yêu cầu SQL là literal tĩnh (`SqlSafeStr`) — định nghĩa sẵn từng câu
/// cho bảng `social_posts`.
macro_rules! social_post_select {
    ($suffix:expr) => {
        concat!(
            "SELECT id, account_id, text, title, status, scheduled_at, published_at, \
             platform_post_id, response_body, error, created_at, updated_at FROM social_posts \
            ",
            $suffix
        )
    };
}

/// Map một hàng `social_posts` → [`SocialPost`] (infallible: mọi cột NOT NULL,
/// `status` qua `SocialPostStatus::from_str_raw`).
fn post_from_row(row: &PgRow) -> SocialPost {
    SocialPost {
        id: row.get("id"),
        account_id: row.get("account_id"),
        text: row.get("text"),
        title: row.get("title"),
        status: SocialPostStatus::from_str_raw(row.get::<String, _>("status").as_str()),
        scheduled_at: row.get("scheduled_at"),
        published_at: row.get::<Option<String>, _>("published_at"),
        platform_post_id: row.get::<String, _>("platform_post_id"),
        response_body: row.get::<String, _>("response_body"),
        error: row.get::<String, _>("error"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

/// Map một hàng `social_accounts` → [`SocialAccount`] (infallible: mọi cột đều
/// NOT NULL, `enabled` là INTEGER 0/1).
fn account_from_row(row: &PgRow) -> SocialAccount {
    SocialAccount {
        id: row.get("id"),
        platform: row.get("platform"),
        label: row.get("label"),
        handle: row.get("handle"),
        credential_env: row.get("credential_env"),
        endpoint: row.get("endpoint"),
        notes: row.get("notes"),
        enabled: row.get::<i32, _>("enabled") != 0,
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

#[async_trait]
impl SocialStore for PostgresStore {
    async fn list_social_accounts(
        &self,
        only_enabled: bool,
    ) -> Result<Vec<SocialAccount>, StoreError> {
        let rows = if only_enabled {
            sqlx::query(social_select!(
                "WHERE enabled = 1 ORDER BY platform, label, id"
            ))
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(social_select!("ORDER BY platform, label, id"))
                .fetch_all(&self.pool)
                .await?
        };
        Ok(rows.iter().map(account_from_row).collect())
    }

    async fn create_social_account(
        &self,
        account: &NewSocialAccount,
    ) -> Result<SocialAccount, StoreError> {
        let now = now_rfc3339();
        let row = sqlx::query(
            "INSERT INTO social_accounts \
             (platform, label, handle, credential_env, endpoint, notes, enabled, \
              created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, 1, $7, $7) \
             RETURNING id, platform, label, handle, credential_env, endpoint, notes, \
                       enabled, created_at, updated_at",
        )
        .bind(&account.platform)
        .bind(&account.label)
        .bind(&account.handle)
        .bind(&account.credential_env)
        .bind(&account.endpoint)
        .bind(&account.notes)
        .bind(&now)
        .fetch_one(&self.pool)
        .await?;
        Ok(account_from_row(&row))
    }

    async fn update_social_account(
        &self,
        id: i64,
        patch: &SocialAccountPatch,
    ) -> Result<bool, StoreError> {
        // Đọc hàng hiện tại để giữ nguyên các trường patch không đụng tới —
        // SQL đích là literal tĩnh, không ghép mệnh đề SET lúc runtime.
        let Some(current) = self.get_social_account(id).await? else {
            return Ok(false);
        };
        let merged = SocialAccount {
            label: patch.label.clone().unwrap_or(current.label),
            handle: patch.handle.clone().unwrap_or(current.handle),
            endpoint: patch.endpoint.clone().unwrap_or(current.endpoint),
            notes: patch.notes.clone().unwrap_or(current.notes),
            enabled: patch.enabled.unwrap_or(current.enabled),
            ..current
        };
        let changed = sqlx::query(
            "UPDATE social_accounts \
             SET updated_at = $1, label = $2, handle = $3, endpoint = $4, notes = $5, \
                 enabled = $6 \
             WHERE id = $7",
        )
        .bind(now_rfc3339())
        .bind(&merged.label)
        .bind(&merged.handle)
        .bind(&merged.endpoint)
        .bind(&merged.notes)
        .bind(i32::from(merged.enabled))
        .bind(id)
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(changed > 0)
    }

    async fn delete_social_account(&self, id: i64) -> Result<bool, StoreError> {
        let changed = sqlx::query("DELETE FROM social_accounts WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok(changed > 0)
    }

    // ─── Hàng đợi bài đăng MXH (M37 Phase 3) ───

    async fn list_social_posts(&self) -> Result<Vec<SocialPost>, StoreError> {
        let rows = sqlx::query(social_post_select!("ORDER BY scheduled_at, id"))
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.iter().map(post_from_row).collect())
    }

    async fn create_social_post(&self, post: &NewSocialPost) -> Result<SocialPost, StoreError> {
        let now = canonical_utc(&post.scheduled_at)
            .map_err(|e| StoreError::Internal(format!("scheduled_at không hợp lệ: {e}")))?;
        let row = sqlx::query(
            "INSERT INTO social_posts \
             (account_id, text, title, status, scheduled_at, created_at, updated_at) \
             VALUES ($1, $2, $3, 'draft', $4, $5, $5) \
             RETURNING id, account_id, text, title, status, scheduled_at, published_at, \
                       platform_post_id, response_body, error, created_at, updated_at",
        )
        .bind(post.account_id)
        .bind(&post.text)
        .bind(&post.title)
        .bind(&now)
        .bind(&now)
        .fetch_one(&self.pool)
        .await?;
        Ok(post_from_row(&row))
    }

    async fn approve_social_post(&self, id: i64) -> Result<bool, StoreError> {
        // Chỉ duyệt draft/failed → queued; queued/published là no-op (D35.11).
        let changed = sqlx::query(
            "UPDATE social_posts \
             SET status = 'queued', error = '', updated_at = $1 \
             WHERE id = $2 AND status IN ('draft', 'failed')",
        )
        .bind(now_rfc3339())
        .bind(id)
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(changed > 0)
    }

    async fn delete_social_post(&self, id: i64) -> Result<bool, StoreError> {
        let changed = sqlx::query("DELETE FROM social_posts WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok(changed > 0)
    }

    async fn due_social_posts(&self, now: &str) -> Result<Vec<SocialPost>, StoreError> {
        let rows = sqlx::query(social_post_select!(
            "WHERE status = 'queued' AND scheduled_at <= $1 ORDER BY scheduled_at, id"
        ))
        .bind(now)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(post_from_row).collect())
    }

    async fn mark_social_post_published(
        &self,
        id: i64,
        platform_post_id: &str,
        response_body: &str,
        published_at: &str,
    ) -> Result<(), StoreError> {
        // Chỉ hiệu lực khi bài còn `queued` — bài bị xoá/đổi trạng thái song song
        // không coi là lỗi (trả Ok(())).
        let _changed = sqlx::query(
            "UPDATE social_posts \
             SET status = 'published', platform_post_id = $2, response_body = $3, \
                 published_at = $4, updated_at = $5 \
             WHERE id = $1 AND status = 'queued'",
        )
        .bind(id)
        .bind(platform_post_id)
        .bind(response_body)
        .bind(published_at)
        .bind(now_rfc3339())
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(())
    }

    async fn mark_social_post_failed(&self, id: i64, error: &str) -> Result<(), StoreError> {
        // Chỉ hiệu lực khi bài còn `queued` (D35.12 — không tự động retry).
        let _changed = sqlx::query(
            "UPDATE social_posts \
             SET status = 'failed', error = $2, updated_at = $3 \
             WHERE id = $1 AND status = 'queued'",
        )
        .bind(id)
        .bind(error)
        .bind(now_rfc3339())
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(())
    }
}

impl PostgresStore {
    /// Đọc một tài khoản theo id — nội bộ cho update; `None` khi không tồn tại.
    async fn get_social_account(&self, id: i64) -> Result<Option<SocialAccount>, StoreError> {
        let row = sqlx::query(social_select!("WHERE id = $1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.as_ref().map(account_from_row))
    }
}
