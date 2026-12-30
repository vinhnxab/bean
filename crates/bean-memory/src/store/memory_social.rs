//! `SocialStore` của [`MemoryStore`] — tách khỏi `memory.rs` để giữ đúng trần số
//! dòng mà test kiến trúc (`tests/architecture.rs`) canh cho thư mục `store/`
//! (cùng mẫu với `memory_push.rs`).
//!
//! Ngữ nghĩa phải **khớp bản PostgreSQL** (`postgres/q_social.rs`): sắp theo
//! platform → label → id, update là hợp nhất trên bản ghi hiện tại. Test dùng
//! chung trong `tests/` chính là ràng buộc này.

use super::memory::MemoryStore;
use super::shared::{now_rfc3339, truncate_chars};
use super::types::{
    NewSocialAccount, NewSocialPost, SocialAccount, SocialAccountPatch, SocialPost,
    SocialPostPatch, SocialPostStatus, StoreError,
};
use crate::traits::traits::SocialStore;

#[async_trait::async_trait]
impl SocialStore for MemoryStore {
    async fn list_social_accounts(
        &self,
        only_enabled: bool,
    ) -> Result<Vec<SocialAccount>, StoreError> {
        let list: Vec<SocialAccount> = self.social_accounts.read().await.clone();
        let mut list: Vec<SocialAccount> = list
            .into_iter()
            .filter(|account| !only_enabled || account.enabled)
            .collect();
        list.sort_by(|a, b| {
            a.platform
                .cmp(&b.platform)
                .then_with(|| a.label.cmp(&b.label))
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(list)
    }

    async fn create_social_account(
        &self,
        account: &NewSocialAccount,
    ) -> Result<SocialAccount, StoreError> {
        let id = {
            let mut next = self.next_social_account_id.write().await;
            let value = *next;
            *next = next.saturating_add(1);
            i64::try_from(value)
                .map_err(|_| StoreError::Internal("social id vượt giới hạn".into()))?
        };
        let now = now_rfc3339();
        let record = SocialAccount {
            id,
            platform: account.platform.clone(),
            label: account.label.clone(),
            handle: account.handle.clone(),
            credential_env: account.credential_env.clone(),
            endpoint: account.endpoint.clone(),
            notes: account.notes.clone(),
            enabled: true,
            created_at: now.clone(),
            updated_at: now,
        };
        self.social_accounts.write().await.push(record.clone());
        Ok(record)
    }

    async fn update_social_account(
        &self,
        id: i64,
        patch: &SocialAccountPatch,
    ) -> Result<bool, StoreError> {
        let mut accounts = self.social_accounts.write().await;
        let Some(existing) = accounts.iter_mut().find(|account| account.id == id) else {
            return Ok(false);
        };
        if let Some(label) = &patch.label {
            existing.label = label.clone();
        }
        if let Some(handle) = &patch.handle {
            existing.handle = handle.clone();
        }
        if let Some(endpoint) = &patch.endpoint {
            existing.endpoint = endpoint.clone();
        }
        if let Some(notes) = &patch.notes {
            existing.notes = notes.clone();
        }
        if let Some(enabled) = patch.enabled {
            existing.enabled = enabled;
        }
        existing.updated_at = now_rfc3339();
        Ok(true)
    }

    async fn delete_social_account(&self, id: i64) -> Result<bool, StoreError> {
        let mut accounts = self.social_accounts.write().await;
        let before = accounts.len();
        accounts.retain(|account| account.id != id);
        let deleted = accounts.len() != before;
        // Cascade: xoá bài đăng của tài khoản (khớp FK ON DELETE CASCADE của PG).
        if deleted {
            let mut posts = self.social_posts.write().await;
            posts.retain(|post| post.account_id != id);
        }
        Ok(deleted)
    }

    // ─── Hàng đợi bài đăng MXH (M37 Phase 3) ───

    async fn list_social_posts(&self) -> Result<Vec<SocialPost>, StoreError> {
        let mut list = self.social_posts.read().await.clone();
        list.sort_by(|a, b| {
            a.scheduled_at
                .as_str()
                .cmp(b.scheduled_at.as_str())
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(list)
    }

    async fn create_social_post(&self, post: &NewSocialPost) -> Result<SocialPost, StoreError> {
        let id = {
            let mut next = self.next_social_post_id.write().await;
            let value = *next;
            *next = next.saturating_add(1);
            i64::try_from(value)
                .map_err(|_| StoreError::Internal("social post id vượt giới hạn".into()))?
        };
        let now = now_rfc3339();
        let record = SocialPost {
            id,
            account_id: post.account_id,
            text: post.text.clone(),
            title: post.title.clone(),
            status: SocialPostStatus::Draft,
            file_path: post.file_path.clone(),
            tiktok_options: post.tiktok_options.clone(),
            scheduled_at: post.scheduled_at.clone(),
            published_at: None,
            platform_post_id: String::new(),
            response_body: String::new(),
            error: String::new(),
            session_id: post.session_id,
            chat_id: post.chat_id.clone(),
            created_at: now.clone(),
            updated_at: now,
        };
        self.social_posts.write().await.push(record.clone());
        Ok(record)
    }

    async fn update_social_post(
        &self,
        id: i64,
        patch: &SocialPostPatch,
    ) -> Result<bool, StoreError> {
        let mut posts = self.social_posts.write().await;
        let Some(post) = posts.iter_mut().find(|post| post.id == id) else {
            return Ok(false);
        };
        // Bài queued đã được ủy quyền đăng, published đã đăng thật — bất biến.
        match post.status {
            SocialPostStatus::Draft | SocialPostStatus::Failed => {}
            SocialPostStatus::Queued | SocialPostStatus::Published => return Ok(false),
        }
        if let Some(account_id) = patch.account_id {
            post.account_id = account_id;
        }
        if let Some(title) = &patch.title {
            post.title = title.clone();
        }
        if let Some(text) = &patch.text {
            post.text = text.clone();
        }
        if let Some(scheduled_at) = &patch.scheduled_at {
            post.scheduled_at = scheduled_at.clone();
        }
        if let Some(file_path) = &patch.file_path {
            post.file_path = file_path.clone();
        }
        if let Some(tiktok_options) = &patch.tiktok_options {
            post.tiktok_options = tiktok_options.clone();
        }
        post.updated_at = now_rfc3339();
        Ok(true)
    }

    async fn approve_social_post(&self, id: i64) -> Result<bool, StoreError> {
        let mut posts = self.social_posts.write().await;
        let Some(post) = posts.iter_mut().find(|post| post.id == id) else {
            return Ok(false);
        };
        // Duyệt là ủy quyền một lần: bài đã queued/published không được reset giờ.
        match post.status {
            SocialPostStatus::Draft | SocialPostStatus::Failed => {
                post.status = SocialPostStatus::Queued;
                post.error = String::new();
                post.updated_at = now_rfc3339();
                Ok(true)
            }
            SocialPostStatus::Queued | SocialPostStatus::Published => Ok(false),
        }
    }

    async fn delete_social_post(&self, id: i64) -> Result<bool, StoreError> {
        let mut posts = self.social_posts.write().await;
        let before = posts.len();
        posts.retain(|post| post.id != id);
        Ok(posts.len() != before)
    }

    async fn due_social_posts(&self, now: &str) -> Result<Vec<SocialPost>, StoreError> {
        let list = self.social_posts.read().await.clone();
        let mut due: Vec<SocialPost> = list
            .into_iter()
            .filter(|post| {
                post.status == SocialPostStatus::Queued && post.scheduled_at.as_str() <= now
            })
            .collect();
        due.sort_by(|a, b| {
            a.scheduled_at
                .as_str()
                .cmp(b.scheduled_at.as_str())
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(due)
    }

    async fn mark_social_post_published(
        &self,
        id: i64,
        platform_post_id: &str,
        response_body: &str,
        published_at: &str,
    ) -> Result<(), StoreError> {
        let mut posts = self.social_posts.write().await;
        let Some(post) = posts.iter_mut().find(|post| post.id == id) else {
            return Ok(());
        };
        if post.status != SocialPostStatus::Queued {
            return Ok(());
        }
        post.status = SocialPostStatus::Published;
        post.platform_post_id = platform_post_id.to_string();
        post.response_body = truncate_chars(response_body, 4000);
        post.published_at = Some(published_at.to_string());
        post.updated_at = now_rfc3339();
        Ok(())
    }

    async fn mark_social_post_failed(&self, id: i64, error: &str) -> Result<(), StoreError> {
        let mut posts = self.social_posts.write().await;
        let Some(post) = posts.iter_mut().find(|post| post.id == id) else {
            return Ok(());
        };
        if post.status != SocialPostStatus::Queued {
            return Ok(());
        }
        post.status = SocialPostStatus::Failed;
        post.error = truncate_chars(error, 1000);
        post.updated_at = now_rfc3339();
        Ok(())
    }
}
