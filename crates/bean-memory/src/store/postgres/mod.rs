//! [`PostgresStore`] — bản cài đặt PostgreSQL + sqlx (M32), async thuần.
//!
//! # Vì sao là thư mục (mirror [`crate::store::sqlite`])
//!
//! Cùng cách cắt **nhóm nghiệp vụ** với bản SQLite (`sqlite/q_*.rs`) để tra cứu
//! hai bản cài đặt song song dễ dàng:
//!
//! ```text
//! postgres/
//! ├─ mod.rs             PostgresStore (pool) + trait Store (compact)
//! ├─ q_session.rs       phiên, summary, danh sách phiên
//! ├─ q_message.rs       tin nhắn, lịch sử phân trang
//! ├─ q_memory.rs        ghi nhớ dài hạn + FTS (plainto_tsquery)
//! ├─ q_task.rs          tác vụ định kỳ: tạo/claim/trạng thái
//! ├─ q_bw.rs            bean world: projects/tasks/notes
//! ├─ q_usage_web.rs     usage token + web sessions
//! ├─ q_outbox.rs        hộp thư đi (retry chủ động)
//! ├─ q_mcp.rs           identity MCP client
//! ├─ q_tool.rs          override bật/tắt tool
//! ├─ q_project_allow.rs cho phép tool theo project
//! ├─ q_push.rs          web push subscription
//! └─ q_confirm.rs       log xác nhận
//! ```
//!
//! Khác sqlite (rusqlite blocking + worker thread, xem `sqlite/mod.rs` — "Bất
//! biến then chốt"): sqlx là async nên mỗi `q_*.rs` cài thẳng trait, không cần
//! lớp `command`/`worker`. Schema/migration nằm ở `crates/bean-db/migrations/`
//! (`sqlx::migrate!`) — tương đương `sqlite/schema.rs`.

mod q_bw;
mod q_confirm;
mod q_mcp;
mod q_memory;
mod q_message;
mod q_outbox;
mod q_project_allow;
mod q_push;
mod q_repair;
mod q_session;
mod q_task;
mod q_tool;
mod q_usage_web;

use async_trait::async_trait;
use bean_db::DbPool;
use bean_llm::LlmProvider;
use bean_types::{Config, SessionId};

use crate::store::StoreError;
use crate::store::compaction::compact_via;

// Tên riêng `repair_interrupted_runs_pg` để không trùng bản sqlite (store/mod.rs
// re-export `repair_interrupted_runs` của sqlite).
pub use q_repair::repair_interrupted_runs as repair_interrupted_runs_pg;

/// Bản cài đặt PostgreSQL của trait [`crate::store::Store`].
pub struct PostgresStore {
    pool: DbPool,
}

impl PostgresStore {
    pub fn new(pool: DbPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl crate::store::Store for PostgresStore {
    // Quy trình nén (đo ngân sách → ranh giới an toàn → tóm tắt → xoá) dùng chung
    // `compact_via` qua trait — đúng cách SqliteStore/MemoryStore đã làm; bản cài
    // đặt chỉ cung cấp `list_messages`/`summary`/`save_summary`/`delete_before`.
    async fn compact(
        &self,
        session: SessionId,
        llm: &dyn LlmProvider,
        config: &Config,
    ) -> Result<(), StoreError> {
        let store: &dyn crate::store::Store = self;
        compact_via(store, session, llm, config).await
    }
}
