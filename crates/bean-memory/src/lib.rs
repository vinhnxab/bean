//! # bean-memory
//!
//! Bộ nhớ bền vững: PostgreSQL (M32, chính; M33: duy nhất), an toàn khi
//! cắt lịch sử, tool bộ nhớ (agents.md mục 8).
//!
//! * [`PostgresStore`] — sqlx async thuần, schema ở `crates/bean-db/migrations/`.
//!   M33: SQLite đã bị xoá khỏi codebase — PostgreSQL là store duy nhất.
//! * [`MemoryStore`] — bản in-memory dùng cho test vòng lặp (giữ nguyên từ M3).
//! * [`safe_cut`] — bất biến số một của tầng này: **không bao giờ** giữ một `tool` result mà
//!   assistant gọi ra nó đã bị loại bỏ (mục 8.3, 22.1).
//! * [`memory_tool`] — `memory_save`/`memory_search` (plainto_tsquery, chuẩn hoá điểm theo nguồn).
//!
//! Context builder theo mục 8.2 nằm ở `bean_core::context` vì nó cần `WorkspaceFs` để
//! đọc `MEMORY.md`/`USER.md` qua path jail.
#![forbid(unsafe_code)]

pub mod memory_tool;
pub mod safe_cut;
pub mod store;
pub mod traits;
pub mod work_tool;

pub use memory_tool::memory_tools;
pub use safe_cut::{
    check_no_orphan_result, extend_start_backwards, find_compaction_start, find_safe_start,
};
pub use store::{
    ConfirmLogEntry, CrmContact, CrmStatus, CrmTouch, FinanceAccount, FinanceAccountKind,
    FinanceBudgetVsActual, FinanceEntryStatus, FinanceFxRate, FinanceInvoice, FinanceInvoiceStatus,
    FinanceJournalEntry, FinanceJournalLine, FinancePeriod, FinancePeriodStatus, FinancePnl,
    FinanceReportRow, JournalSide, LegalDocKind, LegalDocStatus, LegalDocument, McpClientInfo,
    MemoryRecord, MemorySearchHit, MemoryStore, MessageRecord, NewCrmContact, NewCrmTouch,
    NewFinanceAccount, NewFinanceInvoice, NewJournalEntry, NewJournalLine, NewLegalDocument,
    NewPushSubscription, NewScheduledTask, NewSocialAccount, NewSocialPost, NewWorkNote,
    NewWorkProject, NewWorkTask, OutboxEntry, PostgresStore, ProjectAllowStore, ProjectToolAllow,
    PushSubscription, ScheduledTask, SessionSummary, SocialAccount, SocialAccountPatch, SocialPost,
    SocialPostPatch, SocialPostStatus, Store, StoreError, StoredMessage, ToolOverride,
    ToolOverrideStore, WORK_NOTES_MAX_CHARS, WORK_PROJECT_NAME_MAX_CHARS, WORK_TASK_PRIORITIES,
    WORK_TASK_STATUSES, WORK_TASK_TITLE_MAX_CHARS, WebSessionInfo, WorkNote, WorkProject,
    WorkStore, WorkTask, WorkTaskFilter, WorkTaskUpdate, base_minor_for, canonical_utc,
    ensure_daily_budget, ensure_daily_budget_for_model, ensure_role_daily_budget, record_usage,
    record_usage_for_model, record_usage_for_role, validate_work_priority, validate_work_status,
};
pub use work_tool::work_tools;
