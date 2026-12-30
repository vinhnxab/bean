//! Kiểu dữ liệu đi qua ranh giới store: record trả về cho lớp trên, và [`StoreError`].
//!
//! # Vì sao tách khỏi [`super`]
//!
//! Đây là **hợp đồng dữ liệu** của tầng lưu trữ: mọi thứ mà `bean-web` đọc để dựng
//! response, và mọi biến thể lỗi mà lớp trên phải phân nhánh. Chúng không thuộc về
//! bản cài đặt cụ thể nào — `MemoryStore` và `SqliteStore` dùng chung — nên tách riêng
//! giúp đổi một trong hai bản cài đặt không đụng tới kiểu.
//!
//! Quan trọng hơn: đây là **API công khai** (`pub`), được `lib.rs` re-export ra ngoài
//! crate. Giữ nó ở module riêng làm nơi kiểu được sửa đổi là duy nhất — trước khi tách,
//! sửa một struct ở đây còn phải lướt qua 4000 dòng SQL để tìm chỗ dùng nó.
use bean_types::{Message, Outbound, SessionId};
use serde::Serialize;
/// Thông tin một client MCP đã cấu quyền (M25).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct McpClientInfo {
    /// Tên client (không kèm tiền tố).
    pub name: String,
    /// Role mà client được cấp (tương ứng identity `mcp-client:<name>`).
    pub role: String,
    /// Thời điểm cấp token (RFC3339 UTC).
    pub created_at: String,
    /// Thời điểm hết hạn (RFC3339 UTC); rỗng ⇒ không hết hạn.
    pub expires_at: String,
}

/// Lỗi store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Phiên/tham chiếu không tồn tại.
    #[error("phiên không tồn tại: {0}")]
    NotFound(SessionId),
    /// Lỗi nội bộ (SQLite, worker dừng, dữ liệu hỏng…).
    #[error("lỗi nội bộ store: {0}")]
    Internal(String),
    /// Lỗi PostgreSQL/database
    #[error("database error: {0}")]
    DatabaseError(String),
    /// Lỗi serialization
    #[error("serialization error: {0}")]
    SerializationError(String),
    /// Đã chạm hoặc vượt ngân sách token của ngày UTC hiện tại.
    #[error("đã dừng: ngân sách token/ngày đã đạt {used}/{limit} token")]
    BudgetExceeded {
        /// Tổng token đã ghi nhận trong ngày UTC.
        used: u64,
        /// Trần được cấu hình.
        limit: u64,
    },
    /// Dữ liệu vi phạm bất biến nghiệp vụ (M41 kế toán): bút toán lệch Nợ/Có,
    /// thiếu tỷ giá, kỳ đã chốt, hóa đơn trùng số… Lỗi này là **chủ đích thiết kế**
    /// (fail-closed) — tầng trên hiển thị nguyên văn để người gọi tự sửa.
    #[error("{0}")]
    Validation(String),
}

/// Nguồn gốc của một kết quả `memory_search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MemorySource {
    /// Ghi nhớ dài hạn (bảng `memories`).
    Memories,
    /// Lịch sử hội thoại (bảng `messages`).
    Message { session_id: i64 },
}

/// Một kết quả tìm kiếm bộ nhớ.
#[derive(Debug, Clone, Serialize)]
pub struct MemorySearchHit {
    /// Điểm liên quan đã **chuẩn hoá theo nguồn** (`1.0` = liên quan nhất của nguồn đó),
    /// nên so sánh được giữa `memories` và `messages`.
    pub score: f32,
    /// Nội dung (đã cắt theo [`MEMORY_HIT_PREVIEW_CHARS`] với kết quả từ `messages`).
    pub text: String,
    /// Nơi tìm thấy.
    pub source: MemorySource,
}

/// Một message đọc lên kèm số thứ tự trong phiên.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredMessage {
    /// `messages.seq` — tăng dần trong phạm vi một phiên, bắt đầu từ 1.
    pub seq: u64,
    /// Nội dung.
    pub message: Message,
}

/// Thông tin ownership của một session, dùng để Router chống IDOR khi
/// `Incoming.session_id` được client cung cấp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    /// Session cần kiểm tra.
    pub id: SessionId,
    /// Channel sở hữu session.
    pub channel: String,
    /// Chat ID sở hữu session.
    pub chat_id: String,
    /// User ID đã tạo/được phép dùng session.
    pub user_id: String,
    /// Session đã bị archive hay chưa.
    pub archived: bool,
}

/// Metadata session đầy đủ cho REST API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionSummary {
    /// ID session.
    pub id: SessionId,
    /// Channel sở hữu session.
    pub channel: String,
    /// Chat ID.
    pub chat_id: String,
    /// User ID sở hữu session.
    pub user_id: String,
    /// Tiêu đề hiển thị.
    pub title: String,
    /// Đã archive hay chưa.
    pub archived: bool,
    /// Thời điểm tạo RFC3339.
    pub created_at: String,
    /// Thời điểm cập nhật RFC3339.
    pub updated_at: String,
}

/// Message đầy đủ lấy theo ID cho REST API.
#[derive(Debug, Clone, PartialEq)]
pub struct MessageRecord {
    /// ID message trong SQLite.
    pub id: i64,
    /// Session chứa message.
    pub session_id: SessionId,
    /// Thứ tự trong session.
    pub seq: u64,
    /// Nội dung message.
    pub message: Message,
    /// Thời điểm ghi.
    pub created_at: String,
}

/// Một ghi nhớ dài hạn cho REST API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MemoryRecord {
    /// ID ghi nhớ.
    pub id: u64,
    /// Nội dung.
    pub text: String,
    /// Tag.
    pub tags: String,
    /// Thời điểm tạo.
    pub created_at: String,
}

/// Dữ liệu đầu vào khi đăng ký một subscription Web Push (trình duyệt gửi lên).
///
/// Tách khỏi [`PushSubscription`] (bản ghi đầy đủ) theo cùng mẫu
/// `NewScheduledTask`/`ScheduledTask`: bản ghi input không mang dữ liệu server
/// tự quản (số lần gửi lỗi) nên không thể nhầm lẫn ghi đè chúng từ ngoài.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPushSubscription {
    /// URL push service riêng cho trình duyệt này (do push service cấp, bí mật
    /// đối với bên thứ ba nhưng vẫn là dữ liệu không tin cậy từ client — không
    /// bao giờ đưa vào log nguyên văn).
    pub endpoint: String,
    /// Public key ECDH P-256 của trình duyệt (base64url, payload mã hoá).
    pub p256dh: String,
    /// Auth secret 16 byte (base64url) cho HKDF của ECE.
    pub auth: String,
    /// User-Agent của trình duyệt đăng ký — chỉ để hiển thị trong UI.
    pub user_agent: String,
    /// Thời điểm đăng ký RFC3339 UTC.
    pub created_at: String,
}

/// Một subscription Web Push đã lưu, kèm trạng thái runtime của server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PushSubscription {
    /// URL push service (khoá chính).
    pub endpoint: String,
    /// Public key ECDH của trình duyệt.
    pub p256dh: String,
    /// Auth secret cho ECE.
    pub auth: String,
    /// User-Agent của trình duyệt đăng ký.
    pub user_agent: String,
    /// Thời điểm đăng ký RFC3339 UTC.
    pub created_at: String,
    /// Số lần gửi lỗi liên tiếp; gửi thành công reset về 0. Chỉ để chẩn đoán
    /// "điện thoại còn nhận thông báo không" — không tự xoá tại store.
    pub failure_count: u32,
}

// ────────────── M37: sổ tài khoản mạng xã hội (domain marketing) ──────────────

/// Dữ liệu đầu vào khi tạo một tài khoản mạng xã hội.
///
/// Token truy cập **không** đi qua struct này — nó được ghi vào `secrets.env`
/// riêng (M29) và chỉ tên biến (`credential_env`) được lưu. Nhờ vậy store không
/// bao giờ giữ secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSocialAccount {
    /// Nền tảng: `x` | `facebook` | `tiktok` | `youtube` (validate ở tầng REST).
    pub platform: String,
    /// Tên hiển thị, ví dụ "X chính thức".
    pub label: String,
    /// @handle hoặc id trang/tài khoản — chỉ để hiển thị.
    pub handle: String,
    /// Tên biến token trong `secrets.env` (đã sinh từ tầng REST).
    pub credential_env: String,
    /// Đích đăng riêng (tuỳ chọn); rỗng ⇒ dùng preset của nền tảng nếu có.
    pub endpoint: String,
    /// Ghi chú vận hành (không chứa secret).
    pub notes: String,
}

/// Một tài khoản mạng xã hội đã lưu — không có trường secret nào.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SocialAccount {
    pub id: i64,
    /// Nền tảng: `x` | `facebook` | `tiktok` | `youtube`.
    pub platform: String,
    /// Tên hiển thị.
    pub label: String,
    /// @handle hoặc id trang/tài khoản.
    pub handle: String,
    /// Tên biến token trong `secrets.env` — được công khai cho admin để biết
    /// biến nào đang giữ token (giá trị không bao giờ trả về client).
    pub credential_env: String,
    /// Đích đăng riêng (tuỳ chọn); rỗng ⇒ preset của nền tảng.
    pub endpoint: String,
    /// Ghi chú vận hành.
    pub notes: String,
    /// Bật = tool publish được dùng tài khoản này.
    pub enabled: bool,
    /// RFC3339 UTC.
    pub created_at: String,
    /// RFC3339 UTC.
    pub updated_at: String,
}

/// Các trường cho phép sửa trên một tài khoản — `None` = giữ nguyên. Xoá
/// token/số tài khoản không nằm ở đây (REST tự gọi `SecretStore::remove`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SocialAccountPatch {
    pub label: Option<String>,
    pub handle: Option<String>,
    /// Đổi đích đăng riêng (rỗng = xoá, dùng preset).
    pub endpoint: Option<String>,
    pub notes: Option<String>,
    pub enabled: Option<bool>,
}

/// Các trường cho phép sửa trên một bài đăng — `None` = giữ nguyên. Chỉ áp dụng
/// cho bài còn `draft`/`failed`; bài `queued`/`published` là bất biến (đã ủy
/// quyền đăng / đã đăng thật thì không sửa được nội dung).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SocialPostPatch {
    pub account_id: Option<i64>,
    pub title: Option<String>,
    pub text: Option<String>,
    /// Giờ đăng mới, RFC3339 UTC (đã qua [`canonical_utc`] ở tầng REST).
    pub scheduled_at: Option<String>,
    /// (D52.1) Đường video mới tương đối workspace; `Some("")` = xoá (text-only).
    pub file_path: Option<String>,
    /// (D52.1) Lựa chọn TikTok mới (JSON `{}` = về mặc định an toàn).
    pub tiktok_options: Option<serde_json::Value>,
}

/// Trạng thái vòng đời của một bài đăng trong hàng đợi (M37 Phase 3, D35.10):
/// `draft → (duyệt) → queued → (runner đăng đúng giờ) → published`, đăng lỗi rơi
/// về `failed` và duyệt lại để thử lần nữa (D35.12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SocialPostStatus {
    /// Nháp — chưa duyệt, runner **không bao giờ** đăng.
    Draft,
    /// Đã được admin duyệt (D35.11 — ủy quyền một lần), chờ đến giờ đăng.
    Queued,
    /// Đã đăng thành công.
    Published,
    /// Lần đăng cuối thất bại; duyệt lại để thử thêm (không tự retry).
    Failed,
}

impl SocialPostStatus {
    /// Giá trị lưu trong cột `status` (TEXT) — khớp migration `social_posts`.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Queued => "queued",
            Self::Published => "published",
            Self::Failed => "failed",
        }
    }

    /// Parse giá trị raw từ DB; giá trị lạ quy về [`Self::Draft`] — an toàn nhất:
    /// bài không rõ trạng thái thì runner không bao giờ đăng nó.
    #[must_use]
    pub fn from_str_raw(raw: &str) -> Self {
        match raw {
            "queued" => Self::Queued,
            "published" => Self::Published,
            "failed" => Self::Failed,
            _ => Self::Draft,
        }
    }
}

/// Dữ liệu đầu vào khi tạo một bài đăng trong hàng đợi (M37 Phase 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSocialPost {
    /// Tài khoản đăng; phải tồn tại và đang bật (validate ở tầng gọi).
    pub account_id: i64,
    /// Nội dung bài đăng (1–3000 ký tự, validate ở tầng gọi).
    pub text: String,
    /// Tiêu đề tuỳ chọn (rỗng = không gửi khi đăng).
    pub title: String,
    /// Giờ đăng **canonical UTC** (`YYYY-MM-DDTHH:MM:SSZ`) — mọi nơi ghi phải qua
    /// [`canonical_utc`]; so sánh TEXT trong SQL đòi hỏi format khớp từng byte.
    pub scheduled_at: String,
    /// Phiên hội thoại sở hữu bài (nếu có) — dùng để gửi thông báo đăng thành công/
    /// thất bại về đúng kênh qua `Router::notify`; `None` ⇒ không gửi thông báo.
    pub session_id: Option<i64>,
    /// Chat ID của phiên (đúng định dạng kênh) — đi cùng `session_id`.
    pub chat_id: Option<String>,
    /// (D52.1) Đường file video tương đối trong workspace; rỗng = text-only.
    /// TikTok **bắt buộc** video nên bài TikTok từ UI phải khác rỗng khi đăng.
    pub file_path: String,
    /// (D52.1) Lựa chọn TikTok dạng JSON (`{}` = mặc định an toàn `SELF_ONLY`).
    /// Giữ dạng Value ở store — schema do bean-marketing validate lúc đăng.
    pub tiktok_options: serde_json::Value,
}

/// Một bài đăng đã lưu trong hàng đợi — không có trường secret nào.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SocialPost {
    pub id: i64,
    /// Tài khoản đăng (FK `social_accounts` — xoá tài khoản kéo theo bài).
    pub account_id: i64,
    /// Nội dung bài đăng.
    pub text: String,
    /// Tiêu đề tuỳ chọn (rỗng = không gửi khi đăng).
    pub title: String,
    /// Trạng thái vòng đời (xem [`SocialPostStatus`]).
    pub status: SocialPostStatus,
    /// Giờ đăng canonical UTC.
    pub scheduled_at: String,
    /// Thời điểm đăng thật; `None` khi chưa đăng.
    pub published_at: Option<String>,
    /// Id bài trên nền tảng (best-effort trích từ phản hồi, rỗng khi không có).
    pub platform_post_id: String,
    /// Phản hồi nền tảng lần đăng (đã cắt ~4000 ký tự).
    pub response_body: String,
    /// Lỗi lần đăng cuối dạng `[mã] thông báo` — mã ổn định do bean-marketing
    /// gắn (ví dụ `[http_403]`) để UI hiển thị mã thay thông báo dài; đã redact
    /// và cắt ~1000 ký tự. Rỗng khi không có lỗi. Bài cũ trước quy ước này có
    /// thể thiếu tiền tố — UI phải có nhánh dự phòng.
    pub error: String,
    /// Phiên hội thoại sở hữu bài (nếu có) — dùng để gửi thông báo.
    pub session_id: Option<i64>,
    /// Chat ID của phiên (đúng định dạng kênh).
    pub chat_id: Option<String>,
    /// (D52.1) Đường file video tương đối workspace (rỗng = text-only).
    pub file_path: String,
    /// (D52.1) Lựa chọn TikTok dạng JSON (`{}` = mặc định an toàn).
    pub tiktok_options: serde_json::Value,
    /// RFC3339 UTC.
    pub created_at: String,
    /// RFC3339 UTC.
    pub updated_at: String,
}

/// Chuẩn hoá một thời điểm RFC3339 (múi giờ nào cũng được) về **canonical UTC**
/// `YYYY-MM-DDTHH:MM:SSZ` — giây, hậu tố `Z`, đúng 20 ký tự.
///
/// Bắt buộc ở **mọi** nơi ghi `scheduled_at`: runner lọc bài đến hạn bằng so sánh
/// TEXT (`scheduled_at <= now`) nên lệch format là so sai thứ tự **im lặng** —
/// bài không bao giờ được đăng mà không có test nào đỏ (D35.10).
///
/// # Errors
/// Thông điệp tiếng Việt khi chuỗi không phải RFC3339 hợp lệ.
pub fn canonical_utc(input: &str) -> Result<String, String> {
    let trimmed = input.trim();
    let parsed = chrono::DateTime::parse_from_rfc3339(trimmed).map_err(|_| {
        format!("`{input}` không phải thời điểm RFC3339 hợp lệ (ví dụ 2026-12-15T09:30:00Z)")
    })?;
    Ok(parsed
        .with_timezone(&chrono::Utc)
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

/// Dữ liệu đầu vào khi tạo tác vụ định kỳ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewScheduledTask {
    /// Biểu thức cron, được hiểu theo `Config.agent.timezone` và lưu lịch UTC.
    pub cron: String,
    /// Prompt agent.
    pub prompt: String,
    /// Session sẽ chạy task; `None` chỉ dành cho dữ liệu migration cũ.
    pub session_id: Option<SessionId>,
    /// Channel nhận kết quả.
    pub channel: String,
    /// Chat ID nhận kết quả.
    pub chat_id: String,
    /// Danh sách tool được phép chạy tự động.
    pub allowed_tools: Vec<String>,
    /// Lần chạy kế tiếp UTC đã tính sẵn.
    pub next_run: String,
    /// Tác vụ có bật hay không.
    pub enabled: bool,
}

/// Một tác vụ định kỳ đã lưu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScheduledTask {
    /// ID tác vụ.
    pub id: u64,
    /// Biểu thức cron.
    pub cron: String,
    /// Prompt agent.
    pub prompt: String,
    /// Session sở hữu task; `None` với bản ghi cũ chưa migration.
    pub session_id: Option<SessionId>,
    /// Channel nhận kết quả.
    pub channel: String,
    /// Chat ID nhận kết quả.
    pub chat_id: String,
    /// Danh sách tool được phép chạy tự động.
    pub allowed_tools: Vec<String>,
    /// Lần chạy kế tiếp UTC.
    pub next_run: String,
    /// Tác vụ có bật hay không.
    pub enabled: bool,
    /// RFC3339 UTC lúc tạo.
    pub created_at: String,
    /// RFC3339 UTC của lần claim gần nhất.
    pub last_run_at: Option<String>,
    /// Trạng thái runtime gần nhất (pending/running/success/error/skipped).
    pub last_status: String,
}

/// Thông tin phiên đăng nhập sau khi token đã được xác thực.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSessionInfo {
    /// User ID của phiên.
    pub user_id: String,
    /// Thời điểm tạo.
    pub created_at: String,
    /// Thời điểm hết hạn.
    pub expires_at: String,
}

// ---------------------------------------------------------------------------
// Bean World — bảng điều khiển công việc (projects → tasks → notes).
// Subagent (role) là "user" được giao việc; người thật và agent cùng dùng một
// nguồn sự thật duy nhất trong SQLite.
// ---------------------------------------------------------------------------

/// Yêu cầu tạo project mới (tool `project_create` / REST).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewWorkProject {
    /// Tên project, duy nhất, 1..=120 ký tự.
    pub name: String,
    /// Mô tả ngắn mục đích project; có thể rỗng.
    pub description: String,
}

/// Một project trong Bean World.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkProject {
    /// ID project.
    pub id: u64,
    /// Tên project, duy nhất.
    pub name: String,
    /// Mô tả ngắn.
    pub description: String,
    /// `active` hoặc `archived`.
    pub status: String,
    /// RFC3339 UTC lúc tạo.
    pub created_at: String,
    /// RFC3339 UTC lần sửa cuối.
    pub updated_at: String,
}

/// Bộ lọc khi liệt kê task; `None` = không lọc theo trường đó.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct WorkTaskFilter {
    /// Chỉ lấy task của project này.
    pub project_id: Option<u64>,
    /// Chỉ lấy task giao cho role này (khớp chính xác; rỗng = chưa giao).
    pub assignee: Option<String>,
    /// Chỉ lấy task ở trạng thái này (`open`/`in_progress`/`blocked`/`done`).
    pub status: Option<String>,
}

/// Yêu cầu tạo task mới (tool `task_add` / REST).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewWorkTask {
    /// Project chứa task.
    pub project_id: u64,
    /// Tiêu đề việc, 1..=200 ký tự.
    pub title: String,
    /// Thông tin liên quan ban đầu; có thể rỗng.
    pub notes: String,
    /// Role subagent được giao (`developer`, `qa`, `marketing`…); rỗng = chưa giao.
    pub assignee: String,
    /// `low` / `normal` / `high`.
    pub priority: String,
    /// Ai tạo: `user:<id>` hoặc `agent:<role>`.
    pub created_by: String,
}

/// Cập nhật một phần của task; `None` = giữ nguyên trường đó.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct WorkTaskUpdate {
    /// Đổi tiêu đề.
    pub title: Option<String>,
    /// Đổi thông tin liên quan (ghi đè).
    pub notes: Option<String>,
    /// Đổi trạng thái (`open`/`in_progress`/`blocked`/`done`).
    pub status: Option<String>,
    /// Đổi priority (`low`/`normal`/`high`).
    pub priority: Option<String>,
    /// Đổi người được giao; chuỗi rỗng = huỷ giao.
    pub assignee: Option<String>,
}

/// Một task trong Bean World.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkTask {
    /// ID task.
    pub id: u64,
    /// Project chứa task.
    pub project_id: u64,
    /// Tiêu đề việc.
    pub title: String,
    /// Thông tin liên quan.
    pub notes: String,
    /// `open`/`in_progress`/`blocked`/`done`.
    pub status: String,
    /// `low`/`normal`/`high`.
    pub priority: String,
    /// Role được giao; rỗng = chưa giao.
    pub assignee: String,
    /// Ai tạo: `user:<id>` hoặc `agent:<role>`.
    pub created_by: String,
    /// RFC3339 UTC lúc tạo.
    pub created_at: String,
    /// RFC3339 UTC lần sửa cuối.
    pub updated_at: String,
    /// RFC3339 UTC lúc xong; `None` khi chưa xong.
    pub done_at: Option<String>,
}

/// Yêu cầu thêm ghi chú trao đổi vào task (append-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewWorkNote {
    /// Task gắn ghi chú.
    pub task_id: u64,
    /// Ai viết: `user:<id>` hoặc `agent:<role>`.
    pub author: String,
    /// Nội dung ghi chú, 1..=4000 ký tự.
    pub text: String,
}

/// Một ghi chú trao đổi trên task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkNote {
    /// ID ghi chú.
    pub id: u64,
    /// Task chứa ghi chú.
    pub task_id: u64,
    /// Ai viết.
    pub author: String,
    /// Nội dung.
    pub text: String,
    /// RFC3339 UTC lúc viết.
    pub created_at: String,
}

/// Một bản ghi outbox đã tới hạn gửi lại.
#[derive(Debug, Clone, PartialEq)]
pub struct OutboxEntry {
    /// Khoá chính.
    pub id: u64,
    /// Channel adapter cần gửi.
    pub channel: String,
    /// Chat ID đích.
    pub chat_id: String,
    /// Payload đã decode.
    pub payload: Outbound,
    /// Số lần thử đã thực hiện.
    pub attempts: u32,
    /// RFC3339 UTC của lần thử kế tiếp.
    pub next_attempt_at: String,
    /// Lỗi gần nhất, có thể rỗng.
    pub last_error: String,
    /// RFC3339 UTC lúc tạo.
    pub created_at: String,
}

/// Một quyết định xác nhận đã chốt — bản ghi lịch sử của `confirm` (S4).
///
/// Khác với audit log (file JSONL, liệt kê theo thời gian toàn cục), bản ghi này
/// nằm trong SQLite gắn với `session_id` để lịch sử phiên render lại được thẻ
/// xác nhận đúng dòng thời gian, kể cả khi người duyệt bấm từ màn hình khác,
/// tab khác hay sau khi trang đã tải lại.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfirmLogEntry {
    /// Session sở hữu run chứa confirm (với agent con: session **cha** — nơi
    /// người dùng thấy và duyệt).
    pub session_id: SessionId,
    /// Run chứa confirm.
    pub run_id: String,
    /// Id confirm (UNIQUE — lần ghi đầu thắng, chống ghi đè trùng).
    pub confirm_id: String,
    /// Tên tool bị chặn xác nhận.
    pub tool: String,
    /// Mức rủi ro: `safe` | `confirm` | `dangerous`.
    pub risk: String,
    /// Nguyên văn hành động hiển thị cho người duyệt.
    pub prompt: String,
    /// Kết quả: `allowed` | `denied` | `expired`.
    pub outcome: String,
    /// Ai quyết định (actor); rỗng = hệ thống (hết hạn, huỷ run, run kết thúc).
    pub decided_by: String,
    /// Role của agent đang chờ duyệt; rỗng khi RBAC tắt.
    pub role: String,
    /// RFC3339 UTC lúc confirm được yêu cầu.
    pub created_at: String,
    /// RFC3339 UTC lúc confirm được giải quyết.
    pub resolved_at: String,
}

impl From<sqlx::Error> for StoreError {
    fn from(err: sqlx::Error) -> Self {
        match err {
            sqlx::Error::RowNotFound => StoreError::NotFound(SessionId::new(0)),
            _ => StoreError::DatabaseError(err.to_string()),
        }
    }
}

// ── Kiểu sổ kế toán (M41) nằm ở `types_finance.rs` — re-export qua đây để đường
// import `crate::store::FinanceX` và `super::types::FinanceX` giữ nguyên. ──
pub use crate::store::types_finance::{
    FinanceAccount, FinanceAccountKind, FinanceBudgetVsActual, FinanceEntryStatus, FinanceFxRate,
    FinanceInvoice, FinanceInvoiceStatus, FinanceJournalEntry, FinanceJournalLine, FinancePeriod,
    FinancePeriodStatus, FinancePnl, FinanceReportRow, JournalSide, NewFinanceAccount,
    NewFinanceInvoice, NewJournalEntry, NewJournalLine,
};

// ── Kiểu hồ sơ pháp lý (M42) nằm ở `types_legal.rs` — re-export qua đây để
// đường import `crate::store::LegalX` ổn định, cùng lý do với types_finance.
pub use crate::store::types_legal::{
    LegalDocKind, LegalDocStatus, LegalDocument, NewLegalDocument,
};

// ── Kiểu CRM (M43) nằm ở `types_crm.rs` — re-export qua đây để đường import
// `crate::store::CrmX` ổn định, cùng lý do với types_legal.
pub use crate::store::types_crm::{CrmContact, CrmStatus, CrmTouch, NewCrmContact, NewCrmTouch};
