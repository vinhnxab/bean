//! Bộ lưu trữ lịch sử hội thoại (agents.md mục 8).
//!
//! Re-export từ `bean_memory` để giữ import cũ (`bean_core::store::…`)
//! còn hoạt động. Từ **M5**, `SqliteStore` là bản dùng thật (SQLite + FTS5),
//! `MemoryStore` chỉ còn cho test.

pub use bean_memory::memory_tools;
pub use bean_memory::store::{
    self, ConfirmLogEntry, MemoryRecord, MemorySearchHit, MemorySource, MemoryStore, MessageRecord,
    OutboxEntry, ProjectToolAllow, SessionInfo, SessionSummary, SqliteStore, Store, StoreError,
    StoredMessage, WebSessionInfo, WorkNote, WorkProject, WorkTask, WorkTaskFilter, WorkTaskUpdate,
};
pub use bean_memory::work_tools;
// Sub-trait (ISP, xem `bean_memory::traits`) re-export để consumer đi qua facade
// `bean_core::store` không phải phụ thuộu trực tiếp `bean_memory::traits`. Trait `MemoryStore`
// trùng tên struct in-memory `MemoryStore` nên alias `MemoryStoreTrait`.
pub use bean_memory::traits::{
    ConfirmLogStore, McpClientStore, MemoryStore as MemoryStoreTrait, MessageStore, OutboxStore,
    ProjectAllowStore, SessionStore, TaskStore, UsageStore, WebSessionStore,
};
