//! Section `[llm]`, `[tools.web_search]`, `[learning]`, `[embedding]`.

use secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};

use super::secret_serde;
use super::*;

/// `[llm]`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct LlmConfig {
    /// Provider đang dùng.
    pub provider: LlmProviderKind,
    /// Model đang dùng.
    pub model: String,
    /// Danh sách model được phép cho `/model` (mục 10). Rỗng ⇒ chỉ `model`.
    pub allowed_models: Vec<String>,
    /// Tên biến môi trường chứa API key (**không** phải key).
    pub api_key_env: String,
    /// API key đặt trực tiếp qua UI (G3b), lưu trong `bean.toml` — file tự chmod
    /// 0600 khi có key. `None` ⇒ resolve từ `api_key_env`. Ưu tiên: `api_key` > env.
    /// Bọc [`SecretString`] (K30): `Debug` redact, serialize chỉ qua `secret_serde`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "secret_serde"
    )]
    pub api_key: Option<SecretString>,
    /// Ghi đè base URL (dùng cho endpoint không phải OpenAI chính thức / Ollama).
    pub base_url: Option<String>,
    /// Trần token cho mỗi lượt gọi.
    pub max_tokens: u32,
    /// Các profile khai báo tường minh qua `[[llm.providers]]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<LlmProfile>,
    /// Chuỗi profile dự phòng khi provider chính lỗi tạm thời (429/5xx/mạng/timeout
    /// sau khi hết 3 lần retry, hoặc 401/403 key hỏng). Thứ tự = thứ tự thử. Mỗi
    /// tên phải trùng một `[[llm.providers]]` hoặc `"default"`. Rỗng ⇒ tắt failover.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fallback_profiles: Vec<String>,
    /// Ngân sách token/ngày riêng cho model đang hoạt động (khác `security.daily_token_budget`
    /// — toàn instance và `role.daily_token_budget` — mỗi role). Mỗi model/provider có hạn mức
    /// khác nhau (ví dụ model miễn phí hẹp, model trả phí rộng), nên cần theo dõi tách biệt theo
    /// `(ngày, model)`. `None` ⇒ không áp dụng giới hạn riêng cho model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_daily_token_budget: Option<u64>,
    /// Model nhẹ cho tác vụ phụ (compaction, reflection) — `None` = dùng `model`.
    /// Dùng để đỡ chi phí: model mạnh cho vòng chính, model rẻ cho việc máy móc.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small_model: Option<String>,
    /// Mức suy luận gửi kèm request tới endpoint OpenAI-compat (`reasoning_effort`:
    /// `"low"` | `"medium"` | `"high"`). `None` = không gửi trường này.
    ///
    /// Cắt suy luận dài ở nguồn: Qwen3.8 suy luận đốt cả trăm giây trước token đầu
    /// (TTFT max 144s), đẩy `total_ms` sát trần timeout. Chỉ áp cho **model chính**
    /// của provider — lượt gọi small model (compaction/reflection) không kèm trường
    /// này để không làm model phụ không hỗ trợ trả 400. Anthropic bỏ qua (cơ chế
    /// `thinking` riêng). Giữ ở tầng `[llm]` (không nằm trong profile) để giá trị
    /// sống sót qua hot-swap và UI không xoá mất khi lưu profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    /// Bật prompt caching của Anthropic (breakpoint `cache_control` trên system
    /// prompt — phần lặp lại mỗi lượt). Chỉ có tác dụng với provider `anthropic`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prompt_cache: bool,
    /// Profile đang hoạt động — trạng thái runtime, **không** nằm trong `bean.toml`.
    ///
    /// Được persist riêng ở `data.dir/llm-state.json` (module [`llm_state`]). Rỗng
    /// (mặc định serde `skip`) coi như [`DEFAULT_PROFILE_NAME`].
    #[serde(skip)]
    pub active_profile: String,
}

/// Tên profile ngầm định suy từ chính `[llm]` (không cần khai báo tường minh).
pub const DEFAULT_PROFILE_NAME: &str = "default";

/// Trần token mặc định cho mỗi lượt gọi LLM khi profile không khai báo.
pub fn default_max_tokens() -> u32 {
    4096
}

/// Một cấu hình provider hoàn chỉnh, khai báo qua `[[llm.providers]]`.
///
/// Profile là "bản sao" của `[llm]` mang tên: switch profile = copy các trường vào
/// `[llm]` và dựng lại provider runtime (hot-swap). `name = "default"` được dành
/// riêng cho profile ngầm định, không dùng làm tên tường minh.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LlmProfile {
    /// Tên profile, tham chiếu khi switch (ví dụ `ollama`, `openrouter`).
    pub name: String,
    /// Provider LLM.
    pub provider: LlmProviderKind,
    /// Model mặc định khi switch sang profile này.
    pub model: String,
    /// Danh sách model được phép chuyển runtime trong profile. Rỗng ⇒ chỉ `model`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_models: Vec<String>,
    /// Tên biến môi trường chứa API key; rỗng ⇒ provider không cần key (Ollama/vLLM).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key_env: String,
    /// API key dán trực tiếp qua UI (G3b), lưu trong `bean.toml` — file tự chmod 0600
    /// khi có key. `None` ⇒ resolve từ `api_key_env`. Ưu tiên: `api_key` > env.
    /// Bọc [`SecretString`] (K30); router absorb vào `secrets.env` rồi xoá trường này.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "secret_serde"
    )]
    pub api_key: Option<SecretString>,
    /// Base URL ghi đè (endpoint tự host / gateway).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// Trần token cho mỗi lượt gọi.
    #[serde(
        default = "default_max_tokens",
        skip_serializing_if = "is_default_max_tokens"
    )]
    pub max_tokens: u32,
}

fn is_default_max_tokens(value: &u32) -> bool {
    *value == default_max_tokens()
}

// `SecretString` không impl `PartialEq` (chống lộ qua so sánh timing) nên derive
// không dùng được — so sánh thủ công qua `expose_secret`.
//
// Guard (review OCR 2026-11-19): eq **chỉ dùng trong test** và bắt buộc
// destructure đầy đủ `self`/`other` — thêm trường mới vào `LlmProfile` sẽ lỗi
// compile ngay tại đây, không cho phép so sánh "im lặng" bỏ sót trường làm
// `assert_eq!` báo sai. Không bỏ destructure để về dạng `self.x == other.x`.
impl PartialEq for LlmProfile {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            name,
            provider,
            model,
            allowed_models,
            api_key_env,
            api_key,
            base_url,
            max_tokens,
        } = self;
        let Self {
            name: o_name,
            provider: o_provider,
            model: o_model,
            allowed_models: o_allowed_models,
            api_key_env: o_api_key_env,
            api_key: o_api_key,
            base_url: o_base_url,
            max_tokens: o_max_tokens,
        } = other;
        name == o_name
            && provider == o_provider
            && model == o_model
            && allowed_models == o_allowed_models
            && api_key_env == o_api_key_env
            && api_key.as_ref().map(ExposeSecret::expose_secret)
                == o_api_key.as_ref().map(ExposeSecret::expose_secret)
            && base_url == o_base_url
            && max_tokens == o_max_tokens
    }
}

impl Eq for LlmProfile {}

/// Lỗi validate một [`LlmProfile`] trước khi lưu vào `bean.toml` (CRUD từ UI).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{field}: {message}")]
pub struct LlmProfileInvalid {
    /// Trường vi phạm (`name`, `model`, `api_key_env`, `base_url`, `max_tokens`,
    /// `allowed_models`).
    pub field: &'static str,
    /// Thông điệp cho người dùng, không chứa secret.
    pub message: String,
}

impl LlmProfile {
    /// Validate các trường của profile trước khi lưu vào `bean.toml`.
    ///
    /// Tên được kiểm tra riêng bằng [`validate_profile_name`] vì cần danh sách
    /// profile hiện có để xét trùng lặp. Chuỗi vào được kiểm tra **nguyên bản**
    /// (không trim hộ): caller ở ranh giới API phải trim trước khi dựng profile.
    ///
    /// # Errors
    /// [`LlmProfileInvalid`] khi một trường không đạt ràng buộc.
    pub fn validate_for_storage(&self) -> Result<(), LlmProfileInvalid> {
        let invalid = |field: &'static str, message: &str| LlmProfileInvalid {
            field,
            message: message.to_string(),
        };
        if self.model.trim().is_empty() {
            return Err(invalid("model", "model không được rỗng"));
        }
        if self
            .allowed_models
            .iter()
            .any(|model| model.trim().is_empty())
        {
            return Err(invalid(
                "allowed_models",
                "model trong danh sách không được rỗng",
            ));
        }
        if !self.api_key_env.is_empty() && !is_env_var_name(&self.api_key_env) {
            return Err(invalid(
                "api_key_env",
                "phải là tên biến môi trường dạng NAME_ENV",
            ));
        }
        if let Some(key) = &self.api_key {
            if key.expose_secret().trim().is_empty() {
                return Err(invalid(
                    "api_key",
                    "không được rỗng — muốn xoá key đã lưu thì bỏ hẳn trường này",
                ));
            }
            // Key chứa ký tự điều khiển/ẩn (thường do copy-paste lỗi) khiến provider
            // trả 401 "Malformed authentication credential" — chặn ngay ở biên.
            if key.expose_secret().chars().any(char::is_control) {
                return Err(invalid(
                    "api_key",
                    "chứa ký tự điều khiển/ẩn — dán lại key từ nguồn đáng tin cậy",
                ));
            }
        }
        if let Some(base_url) = &self.base_url {
            let rest = base_url
                .strip_prefix("https://")
                .or_else(|| base_url.strip_prefix("http://"));
            if !rest.is_some_and(|rest| !rest.is_empty()) {
                return Err(invalid("base_url", "phải là URL http(s)"));
            }
        }
        if self.max_tokens == 0 {
            return Err(invalid("max_tokens", "phải lớn hơn 0"));
        }
        Ok(())
    }
}

/// Tên biến môi trường: `[A-Z_][A-Z0-9_]*`, kiểm tra trên chuỗi nguyên bản.
fn is_env_var_name(value: &str) -> bool {
    let mut chars = value.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_uppercase() || c == '_');
    first_ok && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// Validate tên profile mới: kebab-case ngắn, không phải `"default"`, không trùng.
///
/// Kiểm tra trên chuỗi nguyên bản — khoảng trắng đầu/cuối tự thất bại ràng buộc
/// ký tự, nên caller không bắt buộc phải trim (nhưng vẫn nên trim ở ranh giới API).
///
/// # Errors
/// [`LlmProfileInvalid`] trên trường `name`.
pub fn validate_profile_name(name: &str, existing: &[LlmProfile]) -> Result<(), LlmProfileInvalid> {
    let invalid = |message: &str| LlmProfileInvalid {
        field: "name",
        message: message.to_string(),
    };
    if name.is_empty() {
        return Err(invalid("tên profile không được rỗng"));
    }
    if name == DEFAULT_PROFILE_NAME {
        return Err(invalid("`default` là tên dành riêng cho profile ngầm định"));
    }
    if name.len() > 64 {
        return Err(invalid("tên profile tối đa 64 ký tự"));
    }
    let mut chars = name.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    let rest_ok = chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !(first_ok && rest_ok) {
        return Err(invalid(
            "chỉ dùng chữ thường, số và dấu gạch ngang (kebab-case)",
        ));
    }
    if existing.iter().any(|profile| profile.name == name) {
        return Err(invalid("tên profile đã tồn tại"));
    }
    Ok(())
}

impl LlmProfile {
    /// Danh sách model mà switch runtime được phép chọn trong profile này.
    #[must_use]
    pub fn effective_allowed_models(&self) -> Vec<String> {
        if self.allowed_models.is_empty() {
            vec![self.model.clone()]
        } else {
            self.allowed_models.clone()
        }
    }
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            provider: LlmProviderKind::Anthropic,
            model: "claude-sonnet-5".to_string(),
            allowed_models: Vec::new(),
            api_key_env: "ANTHROPIC_API_KEY".to_string(),
            api_key: None,
            base_url: None,
            max_tokens: 4096,
            providers: Vec::new(),
            fallback_profiles: Vec::new(),
            model_daily_token_budget: None,
            small_model: None,
            reasoning_effort: None,
            prompt_cache: false,
            active_profile: DEFAULT_PROFILE_NAME.to_string(),
        }
    }
}

impl LlmConfig {
    /// Danh sách model mà `/model` được phép chuyển sang.
    #[must_use]
    pub fn effective_allowed_models(&self) -> Vec<String> {
        if self.allowed_models.is_empty() {
            vec![self.model.clone()]
        } else {
            self.allowed_models.clone()
        }
    }

    /// Tên profile đang hoạt động, đã chuẩn hoá (rỗng ⇒ `"default"`).
    #[must_use]
    pub fn active_profile_name(&self) -> &str {
        if self.active_profile.is_empty() {
            DEFAULT_PROFILE_NAME
        } else {
            &self.active_profile
        }
    }

    /// Tất cả profile có thể switch: profile ngầm định `"default"` đứng đầu,
    /// theo sau là các `[[llm.providers]]` theo thứ tự khai báo.
    #[must_use]
    pub fn profiles(&self) -> Vec<LlmProfile> {
        let mut out = vec![self.as_profile()];
        out.extend(
            self.providers
                .iter()
                .filter(|profile| profile.name != DEFAULT_PROFILE_NAME)
                .cloned(),
        );
        out
    }

    /// Profile theo tên; `"default"` trả profile ngầm định suy từ chính `[llm]`.
    #[must_use]
    pub fn profile(&self, name: &str) -> Option<LlmProfile> {
        if name == DEFAULT_PROFILE_NAME {
            return Some(self.as_profile());
        }
        self.providers.iter().find(|p| p.name == name).cloned()
    }

    /// Suy `[llm]` hiện tại thành profile ngầm định `"default"`.
    #[must_use]
    pub fn as_profile(&self) -> LlmProfile {
        LlmProfile {
            name: DEFAULT_PROFILE_NAME.to_string(),
            provider: self.provider,
            model: self.model.clone(),
            allowed_models: self.allowed_models.clone(),
            api_key_env: self.api_key_env.clone(),
            api_key: self.api_key.clone(),
            base_url: self.base_url.clone(),
            max_tokens: self.max_tokens,
        }
    }

    /// Copy các trường của profile vào `[llm]` (giữ nguyên `providers`) và đánh dấu
    /// `active_profile`. Đây là **duy nhất** nơi ghi profile vào config runtime.
    pub fn apply_profile(&mut self, profile: &LlmProfile) {
        self.provider = profile.provider;
        self.model = profile.model.clone();
        self.allowed_models = profile.allowed_models.clone();
        self.api_key_env = profile.api_key_env.clone();
        self.api_key = profile.api_key.clone();
        self.base_url = profile.base_url.clone();
        self.max_tokens = profile.max_tokens;
        self.active_profile = profile.name.clone();
    }
}

/// Số chiều vector mặc định của `[embedding]` — khớp model mặc định
/// `nvidia/nemotron-3.5-embed-1b` (đã kiểm chứng trả 2048 chiều qua NIM, 2026-12-07).
///
/// Cột DB `embedding vector(2048)` cứng ở migration `20261207_pgvector_hybrid_search.sql`,
/// nên chiều này phải khớp chính xác; đổi model khác chiều cần migration mới (validate
/// chặn sớm ở tầng cấu hình thay vì lỗi mơ hồ lúc INSERT).
pub const DEFAULT_EMBEDDING_DIMENSIONS: u32 = 2048;

/// `[embedding]` — vector nhúng cho hybrid search pgvector (M34, D31.x).
///
/// Mặc định **tắt**: khi `enabled = false` mọi đường vector tắt, search giữ nguyên
/// hành vi FTS thuần của M33. Bật cần: pgvector cài trên cluster (extension `vector`),
/// key embedding (mặc định `NVIDIA_KEY` — NIM là provider duy nhất trong số 3 profile
/// hiện có hỗ trợ `/embeddings`), và model có số chiều khớp
/// [`DEFAULT_EMBEDDING_DIMENSIONS`].
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct EmbeddingConfig {
    /// Bật hybrid search (sinh embedding khi lưu, tìm cosine khi search).
    pub enabled: bool,
    /// Base URL của endpoint OpenAI-compat `/embeddings` (NIM:
    /// `https://integrate.api.nvidia.com/v1`).
    pub base_url: String,
    /// Model embedding (NIM asymmetric: lưu dùng `passage`, tìm dùng `query`).
    pub model: String,
    /// Tên biến môi trường chứa API key (**không** phải key) — theo quy tắc
    /// mục 15.6, mỗi credential dùng biến riêng.
    pub api_key_env: String,
    /// Số chiều vector — phải bằng `DEFAULT_EMBEDDING_DIMENSIONS` (khớp cột DB).
    pub dimensions: u32,
    /// Cắt text trước khi nhúng (ký tự, ranh giới UTF-8 an toàn) — tiết kiệm token
    /// và đủ ngữ cảnh cho một ghi nhớ/lượt chat.
    pub max_text_chars: usize,
    /// Nhúng và tìm cả lịch sử `messages` (mặc định tắt, bài học K5: lượt vừa ghi
    /// thường chiếm top kết quả gây nhiễu — hỏi lại gần như luôn là hit đầu tiên).
    pub search_history: bool,
}

impl Default for EmbeddingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            base_url: "https://integrate.api.nvidia.com/v1".to_string(),
            model: "nvidia/nemotron-3.5-embed-1b".to_string(),
            api_key_env: "NVIDIA_KEY".to_string(),
            dimensions: DEFAULT_EMBEDDING_DIMENSIONS,
            max_text_chars: 4000,
            search_history: false,
        }
    }
}

/// `[tools.web_search]`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebSearchConfig {
    /// Provider tìm kiếm.
    pub provider: WebSearchProvider,
    /// Tên biến môi trường chứa API key (không dùng khi `provider = "searxng"`).
    pub api_key_env: String,
    /// Base URL của SearXNG tự host.
    pub base_url: Option<String>,
}

impl Default for WebSearchConfig {
    fn default() -> Self {
        Self {
            provider: WebSearchProvider::Tavily,
            api_key_env: "TAVILY_API_KEY".to_string(),
            base_url: None,
        }
    }
}

/// Cấu hình learning loop sau run thành công (agents.md mục 17, milestone M15).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct LearningConfig {
    /// Bật reflection và tạo đề xuất skill.
    pub enabled: bool,
    /// Số tool call tối thiểu trong một run trước khi reflection.
    pub min_tool_calls: u32,
    /// Khoảng cách tối thiểu giữa hai đề xuất, tính bằng phút.
    pub proposal_interval_minutes: u64,
}

impl Default for LearningConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_tool_calls: 5,
            proposal_interval_minutes: 60,
        }
    }
}
