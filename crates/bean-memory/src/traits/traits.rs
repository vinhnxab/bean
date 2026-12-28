//! Trait Segregation - Interface Segregation Principle (ISP)
//!
//! # Mục tiêu
//!
//! Tách trait Store lớn (51 methods) thành các traits nhỏ hơn, each với single responsibility.
//! Client chỉ phụ thuộc vào traits họ actually use.
//!
//! # Cấu trúc
//!
//! ```text
//! Store (composite trait - backward compatibility)
//! ├── SessionStore   (14 methods) - session management
//! ├── MessageStore   (12 methods) - message operations
//! ├── MemoryStore    (6 methods)  - long-term memories
//! ├── TaskStore      (11 methods) - scheduled tasks
//! ├── UsageStore     (4 methods)  - token usage tracking
//! ├── OutboxStore    (5 methods)  - outbound messages
//! ├── WebSessionStore (5 methods) - web session management
//! └── McpClientStore (4 methods)  - MCP client management
//! ```
//!
//! (Runtime tool toggle) `ToolOverrideStore` ghi đè bật/tắt tool từ UI: hàng tồn
//! tại trong `tool_overrides` nghĩa là tool **bị tắt**, vắng mặt là bật — schema
//! đồng bộ với registry (xem `bean-tools/src/registry.rs`).
//!
//! (Web Push) `PushStore` quản subscription trình duyệt đăng ký nhận thông báo
//! khi tab đã đóng (Android/PWA): endpoint là khoá chính, gửi 410 Gone thì xoá.

use crate::store::{
    ConfirmLogEntry, CrmContact, CrmTouch, FinanceAccount, FinanceBudgetVsActual,
    FinanceEntryStatus, FinanceInvoice, FinanceInvoiceStatus, FinanceJournalEntry, FinancePeriod,
    FinancePnl, FinanceReportRow, LegalDocKind, LegalDocStatus, LegalDocument, McpClientInfo,
    MemoryRecord, MemorySearchHit, MessageRecord, NewCrmContact, NewCrmTouch, NewFinanceAccount,
    NewFinanceInvoice, NewJournalEntry, NewLegalDocument, NewPushSubscription, NewScheduledTask,
    NewSocialAccount, NewSocialPost, NewWorkNote, NewWorkProject, NewWorkTask, OutboxEntry,
    PushSubscription, ScheduledTask, SessionInfo, SessionSummary, SocialAccount,
    SocialAccountPatch, SocialPost, SocialPostPatch, StoreError, StoredMessage, WebSessionInfo,
    WorkNote, WorkProject, WorkTask, WorkTaskFilter, WorkTaskUpdate,
};
use bean_types::{Message, Outbound, SessionId, Usage};

// ============================================================================ //
// SESSION STORE - Single Responsibility: Session management
// ============================================================================ //

#[async_trait::async_trait]
pub trait SessionStore: Send + Sync {
    /// Lấy ownership của một session để Router kiểm tra `Incoming.session_id`.
    async fn session_info(&self, session: SessionId) -> Result<Option<SessionInfo>, StoreError>;

    /// Lấy id phiên đang hoạt động của `(channel, chat_id)`, tạo mới nếu chưa có.
    async fn ensure_session(
        &self,
        channel: &str,
        chat_id: &str,
        title: &str,
    ) -> Result<SessionId, StoreError>;

    /// Như [`SessionStore::ensure_session`], đồng thời gắn ownership `user_id`.
    async fn ensure_session_for_user(
        &self,
        channel: &str,
        chat_id: &str,
        user_id: &str,
        title: &str,
    ) -> Result<SessionId, StoreError>;

    /// Đánh dấu phiên đã lưu trữ (`/new`) — dữ liệu vẫn còn, chỉ không được chọn nữa.
    async fn archive_session(&self, session: SessionId) -> Result<(), StoreError>;

    /// Ghi đè phần tóm tắt của phiên (dùng cho compaction).
    async fn save_summary(&self, session: SessionId, summary: &str) -> Result<(), StoreError>;

    /// Tạo một session mới, không tái sử dụng session đang active.
    async fn create_session(
        &self,
        channel: &str,
        chat_id: &str,
        user_id: &str,
        title: &str,
    ) -> Result<SessionId, StoreError>;

    /// Tải metadata session đầy đủ cho response web.
    async fn session_summary(
        &self,
        session: SessionId,
    ) -> Result<Option<SessionSummary>, StoreError>;

    /// Tìm session đang hoạt động theo channel/chat, không tạo session mới.
    async fn find_active_session(
        &self,
        channel: &str,
        chat_id: &str,
    ) -> Result<Option<SessionId>, StoreError>;

    /// Liệt kê tác vụ định kỳ đã lưu.
    async fn list_tasks(&self) -> Result<Vec<ScheduledTask>, StoreError>;

    /// Liệt kê session của user, lọc theo q/title và archived.
    async fn list_sessions(
        &self,
        user_id: &str,
        query: Option<&str>,
        archived: Option<bool>,
        limit: usize,
    ) -> Result<Vec<SessionSummary>, StoreError>;

    /// Cập nhật metadata của session sau khi đã kiểm tra ownership.
    async fn update_session(
        &self,
        session: SessionId,
        user_id: &str,
        title: Option<&str>,
        archived: Option<bool>,
    ) -> Result<bool, StoreError>;

    /// Xoá session sau khi đã kiểm tra ownership.
    async fn delete_session(&self, session: SessionId, user_id: &str) -> Result<bool, StoreError>;

    /// Đọc phần tóm tắt của phiên (`None` khi chưa có).
    async fn summary(&self, session: SessionId) -> Result<Option<String>, StoreError>;
}

// ============================================================================ //
// MESSAGE STORE - Single Responsibility: Message operations
// ============================================================================ //

#[async_trait::async_trait]
pub trait MessageStore: Send + Sync {
    /// Ghi một message vào phiên (`seq` và message id do store cấp).
    async fn append(&self, session: SessionId, msg: Message) -> Result<i64, StoreError>;

    /// Lịch sử theo thứ tự cũ → mới.
    async fn history(
        &self,
        session: SessionId,
        before_seq: Option<u64>,
        limit: usize,
    ) -> Result<Vec<Message>, StoreError>;

    /// Số message hiện có của phiên.
    async fn count(&self, session: SessionId) -> Result<u64, StoreError>;

    /// Xoá **toàn bộ message và summary** của phiên (giữ lại bản ghi phiên).
    ///
    /// K6: summary mô tả lịch sử đã xoá — giữ lại sẽ cho context sai lệch, nên
    /// cả hai bản cài đặt phải reset cùng lúc (K7).
    async fn clear(&self, session: SessionId) -> Result<(), StoreError>;

    /// Lấy message đầy đủ theo id.
    async fn message_by_id(&self, id: i64) -> Result<Option<MessageRecord>, StoreError>;

    /// Liệt kê message kèm id DB cho REST.
    async fn list_message_records(
        &self,
        session: SessionId,
        before_seq: Option<u64>,
        limit: usize,
    ) -> Result<Vec<MessageRecord>, StoreError>;

    /// Danh sách message kèm `seq`, cũ → mới (dùng cho compaction + context builder).
    ///
    /// Hợp đồng bộ nhớ: payload base64 của ảnh được giữ nguyên chỉ cho
    /// `KEEP_IMAGE_MESSAGES` ảnh **mới nhất** của phiên; ảnh cũ hơn bị thay bằng
    /// ghi chú văn bản ([`IMAGE_STRIPPED_NOTE`]) — người đọc lịch sử phục vụ
    /// model không bao giờ cần lại base64 cũ, và trần RAM mỗi lần dựng context
    /// không được tỉ lệ với tổng số ảnh trong phiên (OOM 2026-12-27). REST đọc
    /// nguyên vẹn qua [`MessageStore::list_message_records`].
    async fn list_messages(
        &self,
        session: SessionId,
        before_seq: Option<u64>,
        limit: usize,
    ) -> Result<Vec<StoredMessage>, StoreError>;

    /// Xoá các message có `seq < before_seq` (compaction).
    async fn delete_before(&self, session: SessionId, before_seq: u64) -> Result<(), StoreError>;
}

// ============================================================================ //
// MEMORY STORE - Single Responsibility: Long-term memory operations
// ============================================================================ //

#[async_trait::async_trait]
pub trait MemoryStore: Send + Sync {
    /// Liệt kê ghi nhớ dài hạn.
    async fn list_memories(
        &self,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MemoryRecord>, StoreError>;

    /// Xoá một ghi nhớ dài hạn.
    async fn delete_memory(&self, id: u64) -> Result<bool, StoreError>;

    /// Lưu một ghi nhớ dài hạn; trả id vừa tạo.
    async fn memory_save(&self, text: &str, tags: &str) -> Result<u64, StoreError>;

    /// Tìm kiếm FTS5 trong cả `memories` và `messages`, sắp theo BM25.
    ///
    /// `exclude_current_run_of` — khi có (lượt agent đang chạy), loại mọi message
    /// của lượt hiện tại trong session đó, tức mọi message nằm **sau** message
    /// `user` cuối cùng: đối số tool (kể cả chính query vừa gửi) đã được ghi DB
    /// trước khi tool chạy và thường chiếm top kết quả, gây nhiễu cho model (K5).
    /// Slash command chạy ngoài lượt nên truyền `None`.
    async fn memory_search(
        &self,
        query: &str,
        exclude_current_run_of: Option<SessionId>,
    ) -> Result<Vec<MemorySearchHit>, StoreError>;
}

// ============================================================================ //
// TASK STORE - Single Responsibility: Scheduled task operations
// ============================================================================ //

#[async_trait::async_trait]
pub trait TaskStore: Send + Sync {
    /// Liệt kê task thuộc một session (tool model không được thấy task của session khác).
    async fn list_tasks_for_session(
        &self,
        session: SessionId,
    ) -> Result<Vec<ScheduledTask>, StoreError>;

    /// Tạo tác vụ định kỳ và trả bản ghi đã có ID.
    async fn create_task(&self, task: NewScheduledTask) -> Result<ScheduledTask, StoreError>;

    /// Bật/tắt tác vụ; trả bản ghi sau cập nhật hoặc `None` nếu không tồn tại.
    async fn set_task_enabled(
        &self,
        id: u64,
        enabled: bool,
    ) -> Result<Option<ScheduledTask>, StoreError>;

    /// Xoá task chỉ khi nó thuộc session; trả false nếu không tồn tại hoặc sai session.
    async fn delete_task_for_session(
        &self,
        id: u64,
        session: SessionId,
    ) -> Result<bool, StoreError>;

    /// Xoá tác vụ; trả false nếu không tồn tại.
    async fn delete_task(&self, id: u64) -> Result<bool, StoreError>;

    /// Các task đến hạn, cũ nhất trước.
    async fn due_tasks(&self, now: &str, limit: usize) -> Result<Vec<ScheduledTask>, StoreError>;

    /// Atomically claim một task và đẩy lịch sang occurrence kế tiếp.
    async fn claim_task(
        &self,
        id: u64,
        expected_next_run: &str,
        next_run: &str,
        last_run_at: &str,
        status: &str,
    ) -> Result<Option<ScheduledTask>, StoreError>;

    /// Cập nhật trạng thái runtime sau khi run kết thúc.
    async fn set_task_status(&self, id: u64, status: &str) -> Result<bool, StoreError>;
}

// ============================================================================ //
// WORK STORE - Single Responsibility: Bean World (projects → tasks → notes)
// ============================================================================ //

/// Bean World: bảng điều khiển công việc dùng chung giữa người thật và agent.
/// Khác [`TaskStore`] (tác vụ cron của scheduler) — đây là việc làm có trạng thái
/// và người được giao (subagent = "user" trong board).
#[async_trait::async_trait]
pub trait WorkStore: Send + Sync {
    /// Liệt kê project, mới nhất trước.
    async fn list_projects(&self) -> Result<Vec<WorkProject>, StoreError>;

    /// Tạo project; tên trùng trả lỗi `conflict`.
    async fn create_project(&self, project: NewWorkProject) -> Result<WorkProject, StoreError>;

    /// Đổi trạng thái project (`active`/`archived`); `None` nếu không tồn tại.
    async fn set_project_status(
        &self,
        id: u64,
        status: &str,
    ) -> Result<Option<WorkProject>, StoreError>;

    /// Liệt kê task theo bộ lọc, mới nhất trước.
    async fn list_work_tasks(&self, filter: WorkTaskFilter) -> Result<Vec<WorkTask>, StoreError>;

    /// Tạo task; project không tồn tại trả lỗi `not_found`.
    async fn create_work_task(&self, task: NewWorkTask) -> Result<WorkTask, StoreError>;

    /// Cập nhật một phần task; `None` nếu không tồn tại.
    async fn update_work_task(
        &self,
        id: u64,
        update: WorkTaskUpdate,
    ) -> Result<Option<WorkTask>, StoreError>;

    /// Xoá task (ghi chú cascade); trả false nếu không tồn tại.
    async fn delete_work_task(&self, id: u64) -> Result<bool, StoreError>;

    /// Thêm ghi chú trao đổi (append-only); task không tồn tại trả lỗi `not_found`.
    async fn add_work_note(&self, note: NewWorkNote) -> Result<WorkNote, StoreError>;

    /// Ghi chú của một task, cũ nhất trước.
    async fn list_work_notes(&self, task_id: u64) -> Result<Vec<WorkNote>, StoreError>;

    /// Các task chưa xong (open/in_progress/blocked), ưu tiên priority rồi mới nhất —
    /// nguồn cho phần inject vào system prompt.
    async fn open_work_tasks(&self, limit: usize) -> Result<Vec<WorkTask>, StoreError>;
}

// ============================================================================ //
// USAGE STORE - Single Responsibility: Token usage tracking
// ============================================================================ //

#[async_trait::async_trait]
pub trait UsageStore: Send + Sync {
    /// Cộng usage của một lượt gọi LLM vào ngày UTC.
    async fn add_usage(&self, day: &str, usage: Usage) -> Result<(), StoreError>;

    /// Đọc usage theo ngày UTC.
    async fn usage(&self, day: &str) -> Result<Usage, StoreError>;

    /// Cộng usage của **một role** trong ngày UTC (M21.7).
    async fn add_usage_by_role(
        &self,
        day: &str,
        role: &str,
        usage: Usage,
    ) -> Result<(), StoreError>;

    /// Đọc usage của một role trong ngày UTC; chưa có ⇒ `Usage` rỗng.
    async fn usage_by_role(&self, day: &str, role: &str) -> Result<Usage, StoreError>;

    /// Cộng usage của một lượt gọi LLM vào ngày UTC **riêng cho một model** (dùng cho
    /// ngân sách per-model, phân biệt hạn mức của từng model/provider).
    async fn add_usage_by_model(
        &self,
        day: &str,
        model: &str,
        usage: Usage,
    ) -> Result<(), StoreError>;

    /// Đọc usage của một model trong ngày UTC; chưa có ⇒ `Usage` rỗng.
    async fn usage_by_model(&self, day: &str, model: &str) -> Result<Usage, StoreError>;
}

// ============================================================================ //
// OUTBOX STORE - Single Responsibility: Outbound message queue
// ============================================================================ //

#[async_trait::async_trait]
pub trait OutboxStore: Send + Sync {
    /// Lưu outbound để gửi lại; `next_attempt_at` là RFC3339 UTC cố định.
    async fn enqueue_outbound(
        &self,
        channel: &str,
        chat_id: &str,
        payload: &Outbound,
        next_attempt_at: &str,
    ) -> Result<u64, StoreError>;

    /// Các bản ghi outbox đến hạn, cũ nhất trước, tối đa `limit` bản ghi.
    async fn due_outbox(&self, now: &str, limit: usize) -> Result<Vec<OutboxEntry>, StoreError>;

    /// Xoá bản ghi sau khi channel gửi thành công.
    async fn complete_outbox(&self, id: u64) -> Result<(), StoreError>;

    /// Cập nhật lần thử thất bại và lịch retry mới.
    async fn retry_outbox(
        &self,
        id: u64,
        next_attempt_at: &str,
        last_error: &str,
    ) -> Result<(), StoreError>;
}

// ============================================================================ //
// WEB SESSION STORE - Single Responsibility: Web session management
// ============================================================================ //

#[async_trait::async_trait]
pub trait WebSessionStore: Send + Sync {
    /// Tạo bản ghi phiên đăng nhập chỉ lưu hash token.
    async fn create_web_session(
        &self,
        token_hash: Vec<u8>,
        user_id: &str,
        created_at: &str,
        expires_at: &str,
    ) -> Result<(), StoreError>;

    /// Kiểm tra hash token còn hợp lệ theo thời điểm UTC.
    async fn get_web_session(
        &self,
        token_hash: &[u8],
        now: &str,
    ) -> Result<Option<WebSessionInfo>, StoreError>;

    /// Cập nhật last_seen của phiên đăng nhập.
    async fn touch_web_session(&self, token_hash: &[u8], now: &str) -> Result<bool, StoreError>;

    /// Xoá một phiên đăng nhập.
    async fn delete_web_session(&self, token_hash: &[u8]) -> Result<bool, StoreError>;

    /// Xoá toàn bộ phiên đăng nhập (khi đổi mật khẩu).
    async fn delete_all_web_sessions(&self) -> Result<(), StoreError>;
}

// ============================================================================ //
// TOOL OVERRIDE STORE - Single Responsibility: runtime enable/disable tool
// ============================================================================ //

/// Một dòng trong `tool_overrides`: tool được ghi đè bật/tắt tại runtime (UI).
///
/// Vắng mặt trong danh sách ⇒ tool theo **seed** từ `[tools].enabled`; có mặt ⇒
/// override **thắng** seed, `enabled` quyết định trạng thái thật (2 chiều).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOverride {
    pub name: String,
    pub enabled: bool,
}

#[async_trait::async_trait]
pub trait ToolOverrideStore: Send + Sync {
    /// Bật/tắt một tool tại runtime; `updated_by` là ai đã ra quyết định (audit).
    ///
    /// Override là **2 chiều**: cả bật lẫn tắt đều ghi hàng (`enabled` 0/1) — để
    /// thắng được seed từ `[tools].enabled` ở cả hai phía. Idempotent (UPSERT).
    async fn set_tool_enabled(
        &self,
        name: &str,
        enabled: bool,
        updated_by: &str,
    ) -> Result<(), StoreError>;

    /// Mọi override đã lưu (sort theo tên) — nạp lúc khởi động vào registry.
    async fn tool_overrides(&self) -> Result<Vec<ToolOverride>, StoreError>;
}

// ============================================================================ //
// PROJECT ALLOW STORE - Single Responsibility: allowlist tool theo project (D32)
// ============================================================================ //

/// Một dòng trong `project_tool_allows`: tool được người dùng "Luôn cho phép
/// trong project" (D32) — quyết định tường minh, bền vững qua các phiên.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectToolAllow {
    pub project: String,
    pub tool: String,
    pub created_at: String,
    pub created_by: String,
}

#[async_trait::async_trait]
pub trait ProjectAllowStore: Send + Sync {
    /// Cho phép tool cho cả project; `created_by` là ai đã ra quyết định (audit).
    /// Idempotent (UPSERT) — cho phép lại chỉ làm mới metadata.
    async fn allow_tool_for_project(
        &self,
        project: &str,
        tool: &str,
        created_by: &str,
    ) -> Result<(), StoreError>;

    /// Tool đã được allowlist cho project?
    async fn project_tool_allowed(&self, project: &str, tool: &str) -> Result<bool, StoreError>;

    /// Mọi allow đang hiệu lực (sort theo project, tool) — màn quản lý UI.
    async fn project_tool_allows(&self) -> Result<Vec<ProjectToolAllow>, StoreError>;

    /// Thu hồi allow; `false` khi cặp (project, tool) không tồn tại.
    async fn revoke_project_tool_allow(
        &self,
        project: &str,
        tool: &str,
    ) -> Result<bool, StoreError>;
}

// ============================================================================ //
// PUSH STORE - Single Responsibility: Web Push subscriptions
// ============================================================================ //

#[async_trait::async_trait]
pub trait PushStore: Send + Sync {
    /// Lưu subscription trình duyệt; đăng ký lại cùng endpoint cập nhật key
    /// (trình duyệt sinh key mới khi subscribe lại) nhưng **giữ nguyên** số lỗi
    /// đã đếm — đó là trạng thái server, không phải của client.
    async fn upsert_push_subscription(&self, sub: &NewPushSubscription) -> Result<(), StoreError>;

    /// Mọi subscription đã lưu (cũ nhất trước) — push dispatcher duyệt từng cái.
    async fn list_push_subscriptions(&self) -> Result<Vec<PushSubscription>, StoreError>;

    /// Xoá subscription; `false` khi endpoint không tồn tại.
    async fn delete_push_subscription(&self, endpoint: &str) -> Result<bool, StoreError>;

    /// Ghi kết quả lần gửi gần nhất: thành công reset số lỗi, thất bại cộng dồn.
    async fn record_push_outcome(&self, endpoint: &str, ok: bool) -> Result<(), StoreError>;
}

// ============================================================================ //
// SOCIAL STORE - Single Responsibility: sổ tài khoản mạng xã hội (M37)
// ============================================================================ //

#[async_trait::async_trait]
pub trait SocialStore: Send + Sync {
    /// Toàn bộ tài khoản; `only_enabled` lọc sẵn cho đường publish (tool list
    /// luôn lấy tất cả để admin nhìn thấy cả tài khoản đang tắt).
    async fn list_social_accounts(
        &self,
        only_enabled: bool,
    ) -> Result<Vec<SocialAccount>, StoreError>;

    /// Tạo tài khoản; trả bản ghi đầy đủ (kèm id + thời điểm do server sinh).
    async fn create_social_account(
        &self,
        account: &NewSocialAccount,
    ) -> Result<SocialAccount, StoreError>;

    /// Sửa các trường cho phép; `false` khi id không tồn tại.
    async fn update_social_account(
        &self,
        id: i64,
        patch: &SocialAccountPatch,
    ) -> Result<bool, StoreError>;

    /// Xoá tài khoản; `false` khi id không tồn tại. Token trong `secrets.env`
    /// do tầng REST tự xoá — store chỉ quản hàng. Bài đăng của tài khoản bị
    /// kéo theo (khớp FK CASCADE của PostgreSQL).
    async fn delete_social_account(&self, id: i64) -> Result<bool, StoreError>;

    // ─── Hàng đợi bài đăng MXH (M37 Phase 3, D35.10) ───

    /// Danh sách bài đăng, xếp theo giờ đăng → id; UI ghép platform/label bằng
    /// `list_social_accounts`.
    async fn list_social_posts(&self) -> Result<Vec<SocialPost>, StoreError>;

    /// Tạo bài đăng; trạng thái mặc định `draft` — chưa duyệt thì runner không
    /// bao giờ đăng (D35.11). Trả bản ghi đầy đủ (id + thời điểm server sinh).
    async fn create_social_post(&self, post: &NewSocialPost) -> Result<SocialPost, StoreError>;

    /// Sửa các trường của một bài: chỉ hiệu lực khi bài còn `draft`/`failed` —
    /// bài `queued` đã được ủy quyền đăng, bài `published` đã đăng thật, đều là
    /// bất biến. `false` khi id không tồn tại hoặc trạng thái không cho sửa.
    async fn update_social_post(
        &self,
        id: i64,
        patch: &SocialPostPatch,
    ) -> Result<bool, StoreError>;

    /// Duyệt một bài: `draft`/`failed` → `queued`, xoá lỗi cũ. `false` khi id
    /// không tồn tại hoặc đã `queued`/`published` (duyệt là ủy quyền một lần —
    /// duyệt lại bài đã duyệt phải là no-op rõ ràng, không reset giờ đăng).
    async fn approve_social_post(&self, id: i64) -> Result<bool, StoreError>;

    /// Xoá bài đăng; `false` khi id không tồn tại.
    async fn delete_social_post(&self, id: i64) -> Result<bool, StoreError>;

    /// Bài đến hạn đăng: `queued` **và** `scheduled_at <= now` (so sánh TEXT —
    /// format canonical là hợp đồng của [`canonical_utc`]), xếp đúng thứ tự để
    /// runner đăng theo lịch. Chưa duyệt thì không bao giờ nằm trong kết quả.
    async fn due_social_posts(&self, now: &str) -> Result<Vec<SocialPost>, StoreError>;

    /// Ghi kết quả đăng thành công — chỉ hiệu lực khi bài còn `queued` (bài bị
    /// xoá/đổi trạng thái song song là chuyện bình thường, không phải lỗi).
    async fn mark_social_post_published(
        &self,
        id: i64,
        platform_post_id: &str,
        response_body: &str,
        published_at: &str,
    ) -> Result<(), StoreError>;

    /// Ghi kết quả đăng thất bại — chỉ hiệu lực khi bài còn `queued`; duyệt lại
    /// là con đường retry duy nhất (D35.12 — không tự động thử lại).
    async fn mark_social_post_failed(&self, id: i64, error: &str) -> Result<(), StoreError>;
}

// ============================================================================ //
// FINANCE STORE - Single Responsibility: sổ kế toán ghi sổ kép (M41)
// ============================================================================ //
//
// Bất biến mà TẤT CẢ cài đặt phải giữ (D38.x):
// * Cân Nợ/Có theo `amount_base_minor` kiểm ở TẦNG STORE — cả tool lẫn REST
//   đều đi qua đây, không có đường nào ghi sổ lệch.
// * `amount_base_minor` lưu cứng lúc tạo; sửa tỷ giá không đổi dòng đã ghi.
// * Agent chỉ tạo được `draft`: `approve_finance_entry` là con đường duy nhất
//   draft→posted, chỉ tầng REST (admin + step-up) được gọi.
// * Posted bất biến; bút toán sai nêu bằng bút toán đảo (reversing entry).
#[async_trait::async_trait]
pub trait FinanceStore: Send + Sync {
    /// Toàn bộ danh mục tài khoản, sort theo `code`.
    async fn list_finance_accounts(&self) -> Result<Vec<FinanceAccount>, StoreError>;

    /// Thêm/sửa một tài khoản danh mục (UPSERT theo `code`). Tắt `active`
    /// qua cờ riêng — không có đường xoá (danh mục là dữ liệu pháp lý).
    async fn upsert_finance_account(&self, account: &NewFinanceAccount) -> Result<(), StoreError>;

    /// Bật/tắt một tài khoản; `false` khi mã không tồn tại.
    async fn set_finance_account_active(
        &self,
        code: &str,
        active: bool,
    ) -> Result<bool, StoreError>;

    /// Danh sách kỳ, sort theo period tăng dần.
    async fn list_finance_periods(&self) -> Result<Vec<FinancePeriod>, StoreError>;

    /// Chốt một kỳ: `open → closed`; `false` khi kỳ không tồn tại hoặc đã chốt.
    /// Bút toán đã đăng của kỳ chốt vẫn đọc được cho báo cáo — chỉ chặn ghi mới.
    async fn close_finance_period(&self, period: &str) -> Result<bool, StoreError>;

    /// Ghi tỷ giá của một ngày (UPSERT); `currency` phải khác tiền chức năng
    /// — tỷ giá VND/VND là vô nghĩa và bị từ chối.
    async fn set_finance_fx_rate(
        &self,
        currency: &str,
        rate_date: &str,
        rate_scaled: i64,
    ) -> Result<(), StoreError>;

    /// Tra tỷ giá một ngày; `None` khi chưa ghi. Tra VND trả `Some(FINANCE_FX_SCALE)`
    /// (1.0) để dòng gốc VND không cần bảng tra.
    async fn get_finance_fx_rate(
        &self,
        currency: &str,
        rate_date: &str,
    ) -> Result<Option<i64>, StoreError>;

    /// Tạo bút toán NHÁP. Validate đầy đủ tại đây: ngày hợp lệ, kỳ đang mở,
    /// tài khoản tồn tại + đang bật, tiền tệ hợp lệ, mỗi dòng một bên,
    /// tỷ giá ngày chứng từ có đủ, tổng Nợ = tổng Có theo `amount_base_minor`.
    /// Trả bản ghi đầy đủ kèm dòng đã tính `amount_base_minor`.
    async fn create_finance_entry_draft(
        &self,
        entry: &NewJournalEntry,
        created_by: &str,
    ) -> Result<FinanceJournalEntry, StoreError>;

    /// Bút toán theo trạng thái (`None` = tất cả), mới nhất trước, kèm dòng;
    /// `limit` chặn trên để payload không phình vô hạn.
    async fn list_finance_entries(
        &self,
        status: Option<FinanceEntryStatus>,
        limit: u32,
    ) -> Result<Vec<FinanceJournalEntry>, StoreError>;

    /// Duyệt một bút toán: `draft → posted`, ghi người duyệt + thời điểm.
    /// Chỉ hiệu lực khi kỳ còn mở; `false` khi id không tồn tại hoặc đã posted.
    async fn approve_finance_entry(&self, id: i64, approved_by: &str) -> Result<bool, StoreError>;

    /// Bỏ một bút toán nháp (xoá hẳn, cascade dòng); `false` khi id không
    /// tồn tại hoặc đã posted — posted không có đường xoá, sai thì bút toán đảo.
    async fn reject_finance_entry(&self, id: i64) -> Result<bool, StoreError>;

    /// Hóa đơn mới nhất trước; `limit` chặn trên.
    async fn list_finance_invoices(&self, limit: u32) -> Result<Vec<FinanceInvoice>, StoreError>;

    /// Nhập một hóa đơn. Validate tại đây: MST đối tác (10/13 số), mức thuế
    /// 0/5/8/10, `total == net + vat`, ngày hợp lệ, tiền tệ hợp lệ, trùng
    /// (kind, symbol, number) bị từ chối.
    async fn create_finance_invoice(
        &self,
        invoice: &NewFinanceInvoice,
        created_by: &str,
    ) -> Result<FinanceInvoice, StoreError>;

    /// Đổi trạng thái thanh toán; `false` khi id không tồn tại.
    async fn set_finance_invoice_status(
        &self,
        id: i64,
        status: FinanceInvoiceStatus,
    ) -> Result<bool, StoreError>;

    /// Cân đối số phát sinh một kỳ (chỉ bút toán đã đăng), theo tài khoản.
    async fn finance_trial_balance(
        &self,
        period: &str,
    ) -> Result<Vec<FinanceReportRow>, StoreError>;

    /// Lãi/lỗ một kỳ (doanh thu − chi phí, chỉ bút toán đã đăng).
    async fn finance_pnl(&self, period: &str) -> Result<FinancePnl, StoreError>;

    /// Ghi hạn mức ngân sách một kỳ/tài khoản (UPSERT).
    async fn set_finance_budget(
        &self,
        period: &str,
        account_code: &str,
        amount_base_minor: i64,
    ) -> Result<(), StoreError>;

    /// Ngân sách so với thực tế một kỳ: mỗi hàng ngân sách ghép số thực tế đã
    /// đăng (chi phí: tổng Nợ; doanh thu: tổng Có). Ngân sách chưa đặt kỳ này
    /// trả danh sách rỗng — báo cáo "vượt ngân sách" chỉ có ý nghĩa khi có hạn mức.
    async fn finance_budget_vs_actual(
        &self,
        period: &str,
    ) -> Result<Vec<FinanceBudgetVsActual>, StoreError>;
}

// ============================================================================ //
// MCP CLIENT STORE - Single Responsibility: MCP client management
// ============================================================================ //

#[async_trait::async_trait]
pub trait McpClientStore: Send + Sync {
    /// Cấp token cho một client MCP: chỉ lưu **hash** token (M25).
    async fn create_mcp_client(
        &self,
        token_hash: &str,
        name: &str,
        role: &str,
        created_at: &str,
        expires_at: &str,
    ) -> Result<(), StoreError>;

    /// Tra client MCP theo hash token; `None` khi token sai hoặc đã hết hạn.
    async fn get_mcp_client(
        &self,
        token_hash: &str,
        now: &str,
    ) -> Result<Option<McpClientInfo>, StoreError>;

    /// Liệt kê client MCP đã cấp token (theo thời điểm cấp tăng dần).
    async fn list_mcp_clients(&self) -> Result<Vec<McpClientInfo>, StoreError>;

    /// Thu hồi token của một client theo tên; `false` khi không có client đó.
    async fn delete_mcp_client(&self, name: &str) -> Result<bool, StoreError>;
}

// ============================================================================ //
// CONFIRM LOG STORE - Single Responsibility: lịch sử quyết định xác nhận (S4)
// ============================================================================ //

/// Lịch sử quyết định xác nhận gắn với phiên — nguồn cho UI render lại thẻ
/// confirm đã chốt từ REST (pitfall 16: nguồn sự thật là DB, không phải WS).
#[async_trait::async_trait]
pub trait ConfirmLogStore: Send + Sync {
    /// Ghi một quyết định confirm. `confirm_id` trùng thì **bỏ qua** (lần ghi đầu
    /// thắng — khớp quy tắc "ai phản hồi đầu tiên thắng" của registry).
    async fn record_confirm(&self, entry: &ConfirmLogEntry) -> Result<(), StoreError>;

    /// Mọi confirm đã giải quyết của một phiên, theo thời điểm resolve tăng dần.
    async fn list_session_confirms(
        &self,
        session_id: SessionId,
    ) -> Result<Vec<ConfirmLogEntry>, StoreError>;
}

// ============================================================================ //
// LEGAL STORE - Single Responsibility: sổ hồ sơ pháp lý (M42)
// ============================================================================ //

/// Sổ hồ sơ pháp lý (M42, D39) — hợp đồng/giấy phép/biên bản. Tách khỏi
/// `FinanceStore` theo ISP: người đọc hạn kê khai không cần biết schema sổ.
///
/// Vòng đời bất biến: `draft → active` chỉ qua `approve_legal_document` (gọi
/// từ REST step-up — người thật duyệt, D39.3); hết hiệu lực chỉ ĐÁNH DẤU
/// (`expired`/`terminated`), không có đường xoá — lưu trữ ≥ 10 năm (NĐ 41/2018).
#[async_trait::async_trait]
pub trait LegalStore: Send + Sync {
    /// Hồ sơ theo bộ lọc (`None` = tất cả), id tăng dần; `limit` chặn trên.
    async fn list_legal_documents(
        &self,
        kind: Option<LegalDocKind>,
        status: Option<LegalDocStatus>,
        limit: u32,
    ) -> Result<Vec<LegalDocument>, StoreError>;

    /// Tạo hồ sơ NHÁP. Validate tại đây (title bắt buộc, ngày hợp lệ, hiệu lực
    /// ≤ hết hạn, đường dẫn file nội workspace) — tool không tự kiểm lại.
    async fn create_legal_document(
        &self,
        doc: &NewLegalDocument,
        created_by: &str,
    ) -> Result<LegalDocument, StoreError>;

    /// Duyệt hồ sơ: `draft → active`, ghi người duyệt + thời điểm; `false` khi
    /// id không tồn tại hoặc không còn là draft. KHÔNG có tool nào gọi được.
    async fn approve_legal_document(&self, id: i64, approved_by: &str) -> Result<bool, StoreError>;

    /// Đánh dấu hết hạn/chấm dứt trên hồ sơ đang hiệu lực; lỗi Validation khi
    /// hồ sơ không ở trạng thái `active` hoặc trạng thái đích quay ngược đời.
    async fn set_legal_document_status(
        &self,
        id: i64,
        status: LegalDocStatus,
    ) -> Result<bool, StoreError>;
}

// ============================================================================ //
// CRM STORE - Single Responsibility: sổ liên hệ + lượt tiếp xúc (M43)
// ============================================================================ //

/// Sổ CRM (M43) — liên hệ và lượt tiếp xúc. Tách theo ISP cùng mẫu
/// `LegalStore`: người đọc sổ liên hệ không cần biết schema sổ kế toán hay sổ
/// hồ sơ pháp lý.
///
/// Bất biến: liên hệ chỉ ĐÁNH DẤU `archived`, không có đường xoá; lượt tiếp
/// xúc chỉ thêm, không sửa/xoá — lịch sử chăm sóc là nhật ký chỉ-append.
#[async_trait::async_trait]
pub trait CrmStore: Send + Sync {
    /// Liên hệ theo truy vấn (`None` = tất cả), khớp con trên
    /// name/company/email; mặc định ẩn liên hệ đã lưu trữ, `include_archived`
    /// để đọc cả sổ cũ. Id tăng dần, `limit` chặn trên.
    async fn list_crm_contacts(
        &self,
        query: Option<&str>,
        include_archived: bool,
        limit: u32,
    ) -> Result<Vec<CrmContact>, StoreError>;

    /// Một liên hệ theo id; `None` khi không tồn tại.
    async fn get_crm_contact(&self, id: i64) -> Result<Option<CrmContact>, StoreError>;

    /// Tạo liên hệ `active`. Validate tại đây (name bắt buộc ≤ 200, email có
    /// đúng một `@`) — tool không tự kiểm lại.
    async fn create_crm_contact(
        &self,
        contact: &NewCrmContact,
        created_by: &str,
    ) -> Result<CrmContact, StoreError>;

    /// Lưu trữ liên hệ: `active → archived`; `false` khi id không tồn tại
    /// hoặc đã archived (idempotent). KHÔNG có delete.
    async fn archive_crm_contact(&self, id: i64) -> Result<bool, StoreError>;

    /// Lượt tiếp xúc của một liên hệ, MỚI NHẤT trước, `limit` chặn trên.
    async fn list_crm_touches(
        &self,
        contact_id: i64,
        limit: u32,
    ) -> Result<Vec<CrmTouch>, StoreError>;

    /// Ghi một lượt tiếp xúc. Validate tại đây (summary bắt buộc, ngày
    /// `YYYY-MM-DD` hoặc rỗng); liên hệ phải tồn tại.
    async fn create_crm_touch(
        &self,
        touch: &NewCrmTouch,
        created_by: &str,
    ) -> Result<CrmTouch, StoreError>;

    /// Việc tiếp theo đến hạn: lượt tiếp xúc MỚI NHẤT của mỗi liên hệ CHƯA
    /// lưu trữ có `next_action_date` khác rỗng và ≤ `as_of` + `days_ahead`
    /// ngày. `as_of` dạng `YYYY-MM-DD`.
    async fn crm_followups_due(
        &self,
        as_of: &str,
        days_ahead: u32,
        limit: u32,
    ) -> Result<Vec<(CrmContact, CrmTouch)>, StoreError>;
}
