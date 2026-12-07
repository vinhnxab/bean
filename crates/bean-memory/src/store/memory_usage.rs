//! `UsageStore` của [`MemoryStore`] — theo dõi ngân sách token/ngày (tổng, theo role,
//! và theo model) tách khỏi `memory.rs` để giữ đúng trần số dòng mà test kiến trúc
//! canh cho thư mục `store/` (pattern của `memory_work.rs`, `memory_push.rs`).
//!
//! Ngữ nghĩa phải **khớp bản PostgreSQL** (`postgres/q_usage_web.rs`): UPSERT theo `(day, model)`,
//! đọc trả về `Usage::default()` nếu không có bản ghi nào. Test dùng chung trong
//! `tests/` là ràng buộc này.

use super::memory::MemoryStore;
use super::types::StoreError;
use crate::traits::traits::UsageStore;
use bean_types::Usage;

#[async_trait::async_trait]
impl UsageStore for MemoryStore {
    async fn add_usage(&self, day: &str, usage: Usage) -> Result<(), StoreError> {
        let mut values = self.usage.write().await;
        let current = values.entry(day.to_string()).or_default();
        current.input_tokens = current.input_tokens.saturating_add(usage.input_tokens);
        current.output_tokens = current.output_tokens.saturating_add(usage.output_tokens);
        Ok(())
    }

    async fn usage(&self, day: &str) -> Result<Usage, StoreError> {
        Ok(self
            .usage
            .read()
            .await
            .get(day)
            .copied()
            .unwrap_or_default())
    }

    async fn add_usage_by_role(
        &self,
        day: &str,
        role: &str,
        usage: Usage,
    ) -> Result<(), StoreError> {
        let mut values = self.usage_by_role.write().await;
        let current = values
            .entry((day.to_string(), role.to_string()))
            .or_default();
        current.input_tokens = current.input_tokens.saturating_add(usage.input_tokens);
        current.output_tokens = current.output_tokens.saturating_add(usage.output_tokens);
        Ok(())
    }

    async fn usage_by_role(&self, day: &str, role: &str) -> Result<Usage, StoreError> {
        Ok(self
            .usage_by_role
            .read()
            .await
            .get(&(day.to_string(), role.to_string()))
            .copied()
            .unwrap_or_default())
    }

    async fn add_usage_by_model(
        &self,
        day: &str,
        model: &str,
        usage: Usage,
    ) -> Result<(), StoreError> {
        let mut values = self.usage_by_model.write().await;
        let current = values
            .entry((day.to_string(), model.to_string()))
            .or_default();
        current.input_tokens = current.input_tokens.saturating_add(usage.input_tokens);
        current.output_tokens = current.output_tokens.saturating_add(usage.output_tokens);
        Ok(())
    }

    async fn usage_by_model(&self, day: &str, model: &str) -> Result<Usage, StoreError> {
        Ok(self
            .usage_by_model
            .read()
            .await
            .get(&(day.to_string(), model.to_string()))
            .copied()
            .unwrap_or_default())
    }
}
