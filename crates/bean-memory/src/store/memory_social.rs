//! `SocialStore` của [`MemoryStore`] — tách khỏi `memory.rs` để giữ đúng trần số
//! dòng mà test kiến trúc (`tests/architecture.rs`) canh cho thư mục `store/`
//! (cùng mẫu với `memory_push.rs`).
//!
//! Ngữ nghĩa phải **khớp bản PostgreSQL** (`postgres/q_social.rs`): sắp theo
//! platform → label → id, update là hợp nhất trên bản ghi hiện tại. Test dùng
//! chung trong `tests/` chính là ràng buộc này.

use super::memory::MemoryStore;
use super::shared::now_rfc3339;
use super::types::{NewSocialAccount, SocialAccount, SocialAccountPatch, StoreError};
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
        Ok(accounts.len() != before)
    }
}
