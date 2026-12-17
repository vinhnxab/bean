//! Interface lưu trữ lịch sử hội thoại (agents.md mục 8).
//!
//! * **M3**: bản in-memory [`MemoryStore`] — nhanh, dùng cho test vòng lặp và demo.
//! * **M32**: bản PostgreSQL [`PostgresStore`] — bền vững qua khởi động lại, tìm kiếm
//!   `plainto_tsquery` (`memory_search`), compaction ở **ranh giới an toàn** (crate::safe_cut).
//!   M33: PostgreSQL là store **duy nhất** — SQLite đã bị xoá khỏi codebase.
//!
//! Cả hai cùng cài đặt **một** trait [`Store`], nên `agent::run_turn` không cần biết
//! lịch sử đang nằm ở đâu.
//!
//! Bất biến (agents.md mục 8.3, 22.1): không thao tác nào được tách một cặp
//! `assistant(tool_calls)` khỏi các `tool` result của nó — API sẽ trả 400.
//!
//! # Vì sao là thư mục chứ không phải một file
//!
//! Trước đây toàn bộ tầng này nằm trong `store.rs` ~4900 dòng. Số dòng lớn **không**
//! phải do Rust: đo thật thì comment chỉ chiếm 6,7% file. Nguyên nhân là `store.rs`
//! chứa **ba bản của cùng một danh sách 51 thao tác** (khai báo trait + impl của
//! `MemoryStore` + impl của store bền) cộng ~1100 dòng truy vấn SQL và 578 dòng test.
//!
//! Hệ quả thực tế: sửa token client MCP bắt buộc phải mở file chứa cả schema,
//! worker thread và hàng đợi task — và file đó **không có guardrail nào** canh, khác
//! hẳn `router.rs` đã có test chặn hồi quy. Đó là loại rủi ro khó bảo trì nhất: không
//! phải file dài, mà là **file lớn nhất lại ít được bảo vệ nhất**.
//!
//! Cách cắt ở đây theo **ranh giới nghiệp vụ**, không chia đều số dòng:
//!
//! ```text
//! store/
//! ├─ trait_def.rs    trait Store — bề mặt ổn định mà lớp trên chỉ cần biết
//! ├─ types.rs        kiểu record + StoreError (API công khai của crate)
//! ├─ budget.rs       ngân sách token (chính sách tầng trên, phụ thuộc store)
//! ├─ shared.rs       hàm các bản cài đặt PHẢI dùng chung (cắt lịch sử, token)
//! ├─ compaction.rs   quy trình nén lịch sử — bất biến "không cắt đôi cặp tool"
//! ├─ memory.rs       MemoryStore (test double)
//! ├─ tests.rs        test dùng chung cho các bản cài đặt
//! └─ postgres/       PostgresStore: pool sqlx và truy vấn theo nhóm
//! ```
//!
//! # Trait Segregation (ISP - Interface Segregation Principle)
//!
//! Trait `Store` lớn (51 methods) đã được tách thành các traits nhỏ hơn:
//!
//! - [`SessionStore`] - 14 methods cho session management
//! - [`MessageStore`] - 12 methods cho message operations
//! - [`MemoryStore`] - 6 methods cho long-term memories
//! - [`TaskStore`] - 11 methods cho scheduled tasks
//! - [`UsageStore`] - 4 methods cho token usage tracking
//! - [`OutboxStore`] - 5 methods cho outbound messages
//! - [`WebSessionStore`] - 5 methods cho web sessions
//! - [`McpClientStore`] - 4 methods cho MCP clients
//!
//! # SOLID Principles
//!
//! - **I** - Interface Segregation: Clients không phải phụ thuộc vào methods họ không dùng
//! - **D** - Dependency Inversion: Dependencies qua traits, không concrete types

// ---------------------------------------------------------------------------
// Khai báo module
// ---------------------------------------------------------------------------

mod budget;
mod compaction;
// M43: luật CRM dùng chung cả hai bản cài đặt Store.
mod crm_rules;
// M41: luật kế toán dùng chung cả hai bản cài đặt Store.
mod finance_rules;
pub use finance_rules::base_minor_for;
// M42: luật hồ sơ pháp lý dùng chung cả hai bản cài đặt Store.
mod legal_rules;
mod memory;
mod memory_confirm;
mod memory_crm;
mod memory_finance;
mod memory_legal;
mod memory_project_allow;
mod memory_push;
mod memory_social;
mod memory_tool_override;
mod memory_usage;
mod memory_work;
mod shared;
// M33: PostgreSQL là store bền vững duy nhất (serve fail-closed khi thiếu
// `[data].postgres_url_env`). Cùng cài một trait `Store` với MemoryStore;
// contract test trong `tests/` chạy trên cả hai.
mod postgres;
mod trait_def;
mod types;
mod types_crm;
mod types_finance;
mod types_legal;

#[cfg(test)]
mod tests;

/// Hằng số chung: ngưỡng compaction, ước lượng token, giới hạn `memory_search`.
///
/// Ở `mod.rs` chứ không phải module sở hữu từng hằng, vì chúng được **nhiều** module
/// cùng đọc (`shared.rs` đo token, `compaction.rs` áp ngưỡng, `postgres/` cắt preview):
/// đặt ở đây thì đổi một hằng chỉ sửa một chỗ và không phải săn tìm "ai đang giữ nó".
const COMPACT_KEEP_RECENT: usize = 20;
/// Ngưỡng kích hoạt compaction: dùng > 70% ngân sách context (agents.md mục 8.3).
const COMPACT_TRIGGER_PERCENT: u64 = 70;
/// Ước lượng token khi provider không có API đếm: `chars / 4` (agents.md mục 8.2).
const CHARS_PER_TOKEN: u64 = 4;
/// Trần ký tự đưa vào prompt tóm tắt (chặn nổ context khi lịch sử quá dài).
const MAX_SUMMARY_INPUT_CHARS: usize = 48_000;
/// Số kết quả tối đa của một lần `memory_search`.
const MEMORY_SEARCH_LIMIT: usize = 20;
/// Độ dài preview của message trả về từ `memory_search`.
const MEMORY_HIT_PREVIEW_CHARS: usize = 500;

// ---------------------------------------------------------------------------
// Re-export — đây là API công khai của crate
// ---------------------------------------------------------------------------

pub use budget::{
    ensure_daily_budget, ensure_daily_budget_for_model, ensure_role_daily_budget, record_usage,
    record_usage_for_model, record_usage_for_role,
};
pub use memory::MemoryStore;
// M32/M33: PostgreSQL implementation — store bền vững duy nhất.
pub use postgres::{PostgresStore, repair_interrupted_runs};

// Hằng ngữ nghĩa Bean World (validate ở store, dùng chung cả hai bản cài đặt).
pub const WORK_NOTES_MAX_CHARS: usize = 10000;
pub const WORK_PROJECT_NAME_MAX_CHARS: usize = 120;
pub const WORK_TASK_TITLE_MAX_CHARS: usize = 200;
pub const WORK_TASK_PRIORITIES: &[&str] = &["urgent", "high", "normal", "low"];
pub const WORK_TASK_STATUSES: &[&str] = &["open", "in_progress", "blocked", "done"];

pub fn validate_work_priority(p: &str) -> bool {
    WORK_TASK_PRIORITIES.contains(&p)
}

pub fn validate_work_status(s: &str) -> bool {
    WORK_TASK_STATUSES.contains(&s)
}

pub use trait_def::Store;
pub use types::{
    ConfirmLogEntry, CrmContact, CrmStatus, CrmTouch, FinanceAccount, FinanceAccountKind,
    FinanceBudgetVsActual, FinanceEntryStatus, FinanceFxRate, FinanceInvoice, FinanceInvoiceStatus,
    FinanceJournalEntry, FinanceJournalLine, FinancePeriod, FinancePeriodStatus, FinancePnl,
    FinanceReportRow, JournalSide, LegalDocKind, LegalDocStatus, LegalDocument, McpClientInfo,
    MemoryRecord, MemorySearchHit, MemorySource, MessageRecord, NewCrmContact, NewCrmTouch,
    NewFinanceAccount, NewFinanceInvoice, NewJournalEntry, NewJournalLine, NewLegalDocument,
    NewPushSubscription, NewScheduledTask, NewSocialAccount, NewSocialPost, NewWorkNote,
    NewWorkProject, NewWorkTask, OutboxEntry, PushSubscription, ScheduledTask, SessionInfo,
    SessionSummary, SocialAccount, SocialAccountPatch, SocialPost, SocialPostPatch,
    SocialPostStatus, StoreError, StoredMessage, WebSessionInfo, WorkNote, WorkProject, WorkTask,
    WorkTaskFilter, WorkTaskUpdate, canonical_utc,
};

pub use crate::traits::traits::{
    ConfirmLogStore, CrmStore, FinanceStore, LegalStore, McpClientStore,
    MemoryStore as MemoryOpsStore, MessageStore, OutboxStore, ProjectAllowStore, ProjectToolAllow,
    PushStore, SessionStore, TaskStore, ToolOverride, ToolOverrideStore, UsageStore,
    WebSessionStore, WorkStore,
};
