//! `ConfirmLogStore` của [`MemoryStore`] — tách khỏi `memory.rs` để giữ đúng trần
//! số dòng mà test kiến trúc (`tests/architecture.rs`) canh cho thư mục `store/`.
//!
//! Ngữ nghĩa phải **khớp bản PostgreSQL** (`postgres/q_confirm.rs`): `confirm_id`
//! trùng thì bỏ qua (lần ghi đầu thắng), danh sách sắp theo thời điểm resolve tăng dần.
//! Test dùng chung trong `tests.rs` chính là ràng buộc này.

use bean_types::SessionId;

use super::memory::MemoryStore;
use super::types::{ConfirmLogEntry, StoreError};
use crate::traits::traits::ConfirmLogStore;

#[async_trait::async_trait]
impl ConfirmLogStore for MemoryStore {
    async fn record_confirm(&self, entry: &ConfirmLogEntry) -> Result<(), StoreError> {
        let mut log = self.confirm_log.write().await;
        if log.iter().any(|item| item.confirm_id == entry.confirm_id) {
            return Ok(());
        }
        log.push(entry.clone());
        Ok(())
    }

    async fn list_session_confirms(
        &self,
        session_id: SessionId,
    ) -> Result<Vec<ConfirmLogEntry>, StoreError> {
        let log = self.confirm_log.read().await;
        let mut out: Vec<ConfirmLogEntry> = log
            .iter()
            .filter(|item| item.session_id == session_id)
            .cloned()
            .collect();
        out.sort_by(|left, right| {
            left.resolved_at
                .cmp(&right.resolved_at)
                .then_with(|| left.confirm_id.cmp(&right.confirm_id))
        });
        Ok(out)
    }
}
