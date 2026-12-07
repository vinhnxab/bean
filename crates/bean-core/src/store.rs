//! Bộ lưu trữ lịch sử hội thoại (agents.md mục 8).
//!
//! Re-export từ `bean_memory` để giữ import cũ (`bean_core::store::…`)
//! còn hoạt động. Từ **M33**: `PostgresStore` là store bền vững **duy nhất**
//! (SQLite đã bị xoá khỏi codebase), `MemoryStore` chỉ cho test/hermetic run.
//! Cả hai cùng một trait `Store` — selection nằm ở `bean::chat::open_store`,
//! tầng trên chỉ cầm `Arc<dyn Store>`.

pub use bean_memory::memory_tools;
pub use bean_memory::store::{
    self, ConfirmLogEntry, MemoryRecord, MemorySearchHit, MemorySource, MemoryStore, MessageRecord,
    OutboxEntry, PostgresStore, ProjectToolAllow, SessionInfo, SessionSummary, Store, StoreError,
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
