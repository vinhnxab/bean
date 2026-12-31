//! Hợp đồng công khai của Router: [`Channel`], [`Incoming`], [`RouterError`],
//! tùy chọn runtime, dependency và các snapshot trả về adapter.

use super::*;

/// Adapter nhận input và gửi output; không chứa logic agent.
#[async_trait::async_trait]
pub trait Channel: Send + Sync {
    /// Tên đăng ký trong Router.
    fn name(&self) -> &'static str;

    /// Chạy input loop cho tới khi `shutdown` được huỷ.
    async fn run(&self, router: Arc<Router>, shutdown: CancellationToken) -> AnyResult<()>;

    /// Gửi một tin chủ động đã lưu trong DB.
    async fn send(&self, chat_id: &str, out: Outbound) -> AnyResult<()>;
}

/// Tin từ channel chuyển vào Router.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    /// Channel nhận tin.
    pub channel: String,
    /// Chat ID định danh hội thoại.
    pub chat_id: String,
    /// User ID đầy đủ, ví dụ `cli:local`.
    pub user_id: String,
    /// Nội dung hoặc slash command.
    pub text: String,
    /// Session cụ thể; `None` resolve theo `(channel, chat_id, user_id)`.
    pub session_id: Option<SessionId>,
    /// Project profile muốn dùng (M21.1); `None` ⇒ project mặc định.
    pub project: Option<String>,
    /// Lượt này bắt nguồn từ giọng nói push-to-talk (M27).
    ///
    /// `true` ⇒ Router giới hạn lượt chỉ chạy tool `Risk::Safe` (xem
    /// [`bean_types::RolePermissions::restrict_to_safe_only`]) và chèn hướng dẫn trả lời
    /// ngắn vào system prompt. Adapter web đặt cờ này khi tin nhắn đến từ nút mic.
    pub voice: bool,
    /// (D30) Chạy lượt này ở **plan mode**: chặn tool ghi đến khi người dùng duyệt
    /// kế hoạch qua `request_plan_approval` (xem
    /// [`bean_types::RolePermissions::require_plan_approval`]). Đặt qua toggle UI,
    /// slash `/plan <nội dung>` hoặc `bean run --plan`.
    pub plan_mode: bool,
    /// Ảnh đính kèm tin nhắn (gửi ảnh từ chat); `None` khi là tin thuần chữ.
    pub image: Option<ImageBlock>,
}

impl Incoming {
    /// Tạo tin không chỉ định session.
    #[must_use]
    pub fn new(
        channel: impl Into<String>,
        chat_id: impl Into<String>,
        user_id: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        Self {
            channel: channel.into(),
            chat_id: chat_id.into(),
            user_id: user_id.into(),
            text: text.into(),
            session_id: None,
            project: None,
            voice: false,
            plan_mode: false,
            image: None,
        }
    }

    /// Gắn session cụ thể (adapter web dùng để chống IDOR).
    #[must_use]
    pub fn with_session(mut self, session: SessionId) -> Self {
        self.session_id = Some(session);
        self
    }

    /// Gắn project profile (M21.1).
    #[must_use]
    pub fn with_project(mut self, project: impl Into<String>) -> Self {
        self.project = Some(project.into());
        self
    }

    /// Đánh dấu lượt là giọng nói push-to-talk (M27).
    #[must_use]
    pub fn with_voice(mut self, voice: bool) -> Self {
        self.voice = voice;
        self
    }

    /// (D30) Bật plan mode cho lượt: chặn tool ghi đến khi kế hoạch được duyệt.
    #[must_use]
    pub fn with_plan_mode(mut self, plan_mode: bool) -> Self {
        self.plan_mode = plan_mode;
        self
    }

    /// Thay nội dung tin (dùng khi tiền tố `/plan` bị cắt ở [`Router::submit_plan`]).
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    /// Gắn ảnh đính kèm tin nhắn (gửi ảnh từ chat).
    #[must_use]
    pub fn with_image(mut self, image: impl Into<Option<ImageBlock>>) -> Self {
        self.image = image.into();
        self
    }
}

/// Lỗi quyết định của Router.
#[derive(Debug, thiserror::Error)]
pub enum RouterError {
    /// User không nằm trong `agent.allowed_users`.
    #[error("người dùng không được phép: {0}")]
    Forbidden(String),
    /// User ID không mang prefix của channel.
    #[error("user_id không thuộc channel {channel}")]
    InvalidIdentity {
        /// Channel bị từ chối.
        channel: String,
    },
    /// Project profile không tồn tại trong cấu hình (M21.1).
    #[error("project `{0}` không tồn tại trong cấu hình")]
    InvalidProject(String),
    /// Tham số của lệnh/prefix thiếu hoặc sai (D30: `/plan` không có nội dung).
    #[error("`{command}`: {message}")]
    InvalidArguments {
        /// Tên lệnh/prefix vi phạm.
        command: String,
        /// Mô tả cách dùng đúng.
        message: String,
    },
    /// Lỗi store.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Lỗi skill/draft.
    #[error(transparent)]
    Skill(#[from] SkillError),
    /// Lỗi nội bộ không chứa secret.
    #[error("lỗi nội bộ: {0}")]
    Internal(String),
    /// Session không tồn tại hoặc không thuộc user/channel/chat.
    #[error("session không hợp lệ cho user/channel/chat")]
    InvalidSession,
    /// `/new` khi session còn run hoặc queue.
    #[error("session còn run đang hoạt động; hãy dùng /stop trước /new")]
    SessionBusy,
    /// Slash command chưa có trong M8.
    #[error("slash command chưa hỗ trợ: {0}")]
    UnknownCommand(String),
    /// Model không được phép chuyển runtime.
    #[error("model không được phép: {0}")]
    ModelNotAllowed(String),
    /// Confirm đã resolve hoặc không tồn tại.
    #[error("confirm không tồn tại hoặc đã được phân giải")]
    ConfirmNotFound,
    /// Confirm thuộc user khác.
    #[error("actor không được phân giải confirm của user khác")]
    ConfirmForbidden,
    /// Channel đã đăng ký.
    #[error("channel đã đăng ký: {0}")]
    DuplicateChannel(String),
    /// Không có Tokio runtime khi start worker.
    #[error("Router cần Tokio runtime để start worker outbox")]
    NoRuntime,
    /// State nội bộ bị poison.
    #[error("state nội bộ Router không khả dụng")]
    StatePoisoned,
    /// OS không cấp được entropy.
    #[error("không sinh được ID ngẫu nhiên: {0}")]
    Random(String),
    /// (M25) Client MCP gọi thẳng tool ngoài danh sách được expose.
    ///
    /// Tách khỏi [`Self::Forbidden`] vì đây không phải "sai vai trò" mà là **gọi thẳng
    /// tên tool không thuộc bề mặt MCP** — `Plan.md` M25 yêu cầu phải *từ chối*, chứ không
    /// được chỉ ẩn khỏi `tools/list`.
    #[error("tool `{0}` không được expose qua MCP server")]
    ToolNotExposed(String),
    /// Profile provider không tồn tại trong cấu hình (hot-swap provider).
    #[error("profile provider không tồn tại: {0}")]
    ProfileNotFound(String),
    /// Dựng provider LLM mới thất bại (thiếu key, sai base_url…). Thông điệp lấy từ
    /// [`bean_llm::LlmError`] — chỉ nêu tên biến môi trường, không bao giờ chứa giá trị key.
    #[error("không dựng được provider LLM: {0}")]
    LlmProvider(String),
    /// Không ghi được file trạng thái LLM — switch bị từ chối nguyên vẹn (config không đổi).
    #[error("không ghi được trạng thái LLM: {0}")]
    Persist(String),
    /// Profile mới/sửa không đạt validate (tên, model, api_key_env…).
    #[error("profile không hợp lệ: {0}")]
    ProfileInvalid(String),
    /// Tên profile đã tồn tại trong `[[llm.providers]]`.
    #[error("tên profile đã tồn tại: {0}")]
    ProfileExists(String),
    /// Profile đang active — phải switch sang profile khác trước khi xoá.
    #[error("profile đang hoạt động, không thể xoá: {0}")]
    ProfileActive(String),
    /// Profile `"default"` là cấu hình `[llm]` ngầm định, không sửa/xoá được qua API.
    #[error("profile `default` là cấu hình [llm] ngầm định, không sửa/xoá được")]
    DefaultProfileReadonly,
    /// Không ghi được `bean.toml` — CRUD profile bị từ chối nguyên vẹn.
    #[error("không ghi được file cấu hình: {0}")]
    ConfigPersist(String),
    /// (M29) Router không được cấp khoá secret — thao tác key từ UI bị từ chối.
    #[error("tiến trình không có khoá secret (secrets.env); key chỉ resolve từ biến môi trường")]
    SecretUnavailable,
    /// (M29) Ghi/xoá slot trong `secrets.env` thất bại.
    #[error("không ghi được secret: {0}")]
    SecretWrite(String),
}

impl RouterError {
    /// Mã lỗi ổn định cho adapter, không chứa nội dung bí mật.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Forbidden(_) | Self::InvalidIdentity { .. } => "forbidden",
            Self::InvalidProject(_) => "invalid_project",
            Self::InvalidArguments { .. } => "invalid_arguments",
            Self::Store(_) => "store",
            Self::Skill(_) => "skill_draft",
            Self::Internal(_) => "internal",
            Self::InvalidSession => "invalid_session",
            Self::SessionBusy => "session_busy",
            Self::UnknownCommand(_) => "unknown_command",
            Self::ModelNotAllowed(_) => "model_not_allowed",
            Self::ConfirmNotFound => "confirm_not_found",
            Self::ConfirmForbidden => "confirm_forbidden",
            Self::DuplicateChannel(_) => "duplicate_channel",
            Self::NoRuntime => "no_runtime",
            Self::StatePoisoned => "router_state",
            Self::Random(_) => "random_unavailable",
            Self::ToolNotExposed(_) => "tool_not_exposed",
            Self::ProfileNotFound(_) => "profile_not_found",
            Self::LlmProvider(_) => "provider_build_failed",
            Self::Persist(_) => "llm_state_unwritable",
            Self::ProfileInvalid(_) => "profile_invalid",
            Self::ProfileExists(_) => "profile_exists",
            Self::ProfileActive(_) => "profile_active",
            Self::DefaultProfileReadonly => "default_readonly",
            Self::ConfigPersist(_) => "config_unwritable",
            Self::SecretUnavailable => "secret_unavailable",
            Self::SecretWrite(_) => "secret_write_failed",
        }
    }
}

/// Tùy chọn runtime, test có thể rút ngắn timeout/backoff.
#[derive(Clone)]
pub struct RouterOptions {
    /// Sức chứa broadcast.
    pub event_capacity: usize,
    /// Timeout confirm (mặc định 300 giây).
    pub confirm_timeout: Duration,
    /// Chu kỳ quét outbox.
    pub outbox_poll_interval: Duration,
    /// Backoff lần đầu.
    pub outbox_base_delay: Duration,
    /// Trần backoff.
    pub outbox_max_delay: Duration,
    /// Kho secret của tiến trình (M29: `data.dir/secrets.env`).
    ///
    /// `None` (mặc định — test, `mcp serve`) = resolve key chỉ từ biến môi trường.
    /// Khi có, mọi resolve key của Router theo thứ tự D19.3: env > `secrets.env` >
    /// chưa đặt; và CRUD profile từ UI ghi key dán vào file này thay vì `bean.toml`.
    /// `serve` và `chat`/`run` (M40: provider ghim theo role dựng bên trong Router
    /// cần đọc `secrets.env`) đều phải wire khoá này.
    pub secrets: Option<Arc<bean_settings::SecretStore>>,
    /// Factory dựng provider cho role có model chuyên trách (M40/D37).
    ///
    /// `None` (mặc định) = `bean_llm::build_provider` thật. Test inject để dựng
    /// provider giả không cần mạng/key — cùng mục đích với `switch_llm_provider_with`.
    pub provider_factory: Option<super::status::SharedProviderFactory>,
}

impl std::fmt::Debug for RouterOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RouterOptions")
            .field("event_capacity", &self.event_capacity)
            .field("confirm_timeout", &self.confirm_timeout)
            .field("outbox_poll_interval", &self.outbox_poll_interval)
            .field("outbox_base_delay", &self.outbox_base_delay)
            .field("outbox_max_delay", &self.outbox_max_delay)
            .field(
                "secrets",
                &self
                    .secrets
                    .as_ref()
                    .map(|store| store.path().display().to_string()),
            )
            .finish()
    }
}

impl Default for RouterOptions {
    fn default() -> Self {
        Self {
            event_capacity: DEFAULT_EVENT_CAPACITY,
            confirm_timeout: Duration::from_secs(300),
            outbox_poll_interval: Duration::from_secs(1),
            outbox_base_delay: Duration::from_secs(1),
            outbox_max_delay: Duration::from_secs(300),
            secrets: None,
            provider_factory: None,
        }
    }
}

/// Dependency cần thiết để Router chạy agent.
pub struct RouterDeps {
    /// Cấu hình agent.
    pub config: Config,
    /// Store lịch sử/outbox.
    pub store: Arc<dyn Store>,
    /// Registry tool dùng chung.
    pub registry: Arc<ToolRegistry>,
    /// Provider LLM.
    pub llm: Arc<dyn LlmProvider>,
    /// Audit log tùy chọn.
    pub audit: Option<Arc<AuditLog>>,
    /// Index skill `name: description` cho `/skills` và system prompt.
    pub skills_index: String,
    /// Catalog dùng cho learning, duyệt draft và reload sau khi kích hoạt.
    pub skills: Option<SkillCatalog>,
    /// Đường dẫn file persist lựa chọn provider (`data.dir/llm-state.json`).
    ///
    /// `None` = không persist (test); mọi switch vẫn đổi runtime nhưng sẽ mất khi restart.
    pub llm_state_path: Option<std::path::PathBuf>,
    /// Đường dẫn `bean.toml` để CRUD profile provider từ UI ghi lại.
    ///
    /// `None` (test, `--fake-llm`, `chat`) = profile chỉ tồn tại trong RAM; adapter
    /// web hỏi [`Router::llm_profiles_writable`] để trả 503 thay vì giả vờ lưu.
    pub config_path: Option<std::path::PathBuf>,
    /// Snapshot `[llm]` **gốc** từ `bean.toml`, làm profile `"default"`.
    ///
    /// Phải được chụp TRƯỚC khi caller áp trạng thái persist vào `config` — nếu lấy
    /// từ `config` sau đó thì `"default"` sẽ là lựa chọn đã lưu, và switch về
    /// `"default"` thành no-op. Test truyền `config.llm.as_profile()`.
    pub default_profile: bean_types::config::LlmProfile,
    /// Provider STT/TTS cho push-to-talk (M27); `None` khi voice chưa cấu hình.
    pub speech: Option<Arc<dyn bean_speech::SpeechProvider>>,
    /// Kho checkpoint workspace (D26); `None` khi tính năng tắt.
    pub checkpoints: Option<Arc<CheckpointStore>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunningInfo {
    /// ID run.
    pub run_id: RunId,
    /// Session của run.
    pub session_id: SessionId,
    /// Role sở hữu run; `None` khi RBAC tắt.
    pub role: Option<String>,
    /// Kế hoạch bước mới nhất của run (D25); rỗng khi model chưa gọi `update_plan`.
    /// Nằm trong snapshot để client nối lại giữa chừng khôi phục được.
    pub plan: Vec<PlanStep>,
}

/// Snapshot phần `[llm]` của cấu hình runtime, đọc qua cùng `RwLock` mà `/model`
/// dùng — adapter web đọc từ đây thay vì giữ bản config tĩnh lúc khởi động.
/// Không chứa giá trị secret: `key_configured` chỉ là cờ "biến môi trường có giá trị".
#[derive(Debug, Clone, PartialEq)]
pub struct LlmRuntimeConfig {
    /// Provider đang dùng.
    pub provider: LlmProviderKind,
    /// Model đang dùng.
    pub model: String,
    /// Danh sách model được phép chuyển runtime.
    pub allowed_models: Vec<String>,
    /// Tên biến môi trường chứa API key (không phải giá trị).
    pub api_key_env: String,
    /// Base URL ghi đè (openai_compat / Ollama).
    pub base_url: Option<String>,
    /// Trần token output của một lượt gọi.
    pub max_tokens: u32,
    /// `true` khi biến môi trường `api_key_env` tồn tại và khác rỗng trong process.
    pub key_configured: bool,
}

/// Một profile provider trong danh sách switch (hot-swap), đã khử secret.
#[derive(Debug, Clone, PartialEq)]
pub struct LlmProfileInfo {
    /// Tên profile (`"default"` là profile ngầm định từ `[llm]` lúc khởi động).
    pub name: String,
    /// Provider LLM.
    pub provider: LlmProviderKind,
    /// Model mặc định của profile.
    pub model: String,
    /// Model được phép chọn trong profile.
    pub allowed_models: Vec<String>,
    /// Base URL ghi đè.
    pub base_url: Option<String>,
    /// Trần token cho mỗi lượt gọi của profile.
    pub max_tokens: u32,
    /// Tên biến môi trường chứa API key (không phải giá trị); rỗng = không cần key.
    pub api_key_env: String,
    /// `true` khi biến môi trường (nếu cần) có giá trị trong process.
    pub key_configured: bool,
    /// 4 ký tự cuối của key đã resolve (env hoặc `secrets.env`, vd `"••••ed6"`);
    /// `None` = chưa có key nào cấu hình cho profile.
    pub api_key_hint: Option<String>,
    /// `true` khi profile đang có hiệu lực.
    pub active: bool,
}

/// Ý định thay đổi API key của profile khi sửa từ UI — tách bạch ba semantics
/// "giữ nguyên / xoá / thay mới" để form để trống không vô tình xoá key đã lưu.
///
/// M29: `Set`/`Clear` thao tác trên `secrets.env` (dưới tên biến `api_key_env`
/// của profile) chứ không ghi vào `bean.toml` nữa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiKeyUpdate {
    /// Body không gửi trường `api_key` ⇒ giữ key hiện tại của profile.
    Keep,
    /// Body gửi chuỗi rỗng ⇒ xoá key đã lưu (quay lại resolve từ env).
    Clear,
    /// Body gửi key mới ⇒ ghi vào `secrets.env` dưới tên `api_key_env`.
    Set(String),
}

/// Confirm đang chờ, dùng để đồng bộ sau reconnect.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingConfirmInfo {
    /// Server time when approval was requested.
    pub requested_at: String,
    /// ID confirm.
    pub confirm_id: ConfirmId,
    /// Session của run.
    pub session_id: SessionId,
    /// ID run.
    pub run_id: RunId,
    /// Nội dung hành động.
    pub prompt: String,
    /// Mức rủi ro.
    pub risk: Risk,
    /// Có cho phép allow-in-session hay không.
    pub allow_session_option: bool,
    /// Có cho phép "Luôn cho phép (project)" hay không (D32).
    pub allow_project_option: bool,
    /// Timeout còn lại/được yêu cầu, tính bằng giây.
    pub timeout_seconds: u32,
    /// Role của agent đang chờ duyệt; `None` khi RBAC tắt.
    pub role: Option<String>,
    /// (D50.1) Giải thích một dòng do model viết cho thẻ xác nhận; `None` khi model
    /// không viết. Chỉ để hiển thị — prompt nguyên văn vẫn đi kèm.
    pub purpose: Option<String>,
}

/// Snapshot atomically đọc từ Router state.
#[derive(Debug, Clone, PartialEq)]
pub struct RouterSnapshot {
    /// Các run đang active.
    pub running: Vec<RunningInfo>,
    /// Các confirm đang chờ.
    pub pending_confirms: Vec<PendingConfirmInfo>,
    /// Agent con đang chạy theo role (S5): role → số agent con. Tách khỏi `running`
    /// vì run agent con không nằm trong hàng đợi — gộp vào sẽ làm `Sync` gửi run giả
    /// về client chat (client tính trạng thái "đang chạy" theo session thật).
    pub subagent_active: HashMap<String, usize>,
}
