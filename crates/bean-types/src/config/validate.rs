//! Kiểm tra cấu hình lõi: rbac, projects, paths, web/kênh + validator dùng chung.

use std::collections::BTreeSet;

use crate::rbac::{NO_ACCESS_ROLE, WILDCARD_TAG};

use super::error::expand_tilde;
use super::error::invalid;
use super::validate_integrations::is_valid_mcp_name;
use super::validators::validate_http_url;
use super::*;

impl Config {
    /// Kiểm tra bảng `[[roles]]` và `agent.user_roles` (M21.2, M21.6).
    pub(super) fn validate_rbac(&self) -> Result<(), ConfigError> {
        let mut seen = BTreeSet::new();
        for role in &self.roles {
            let name = role.name.trim();
            if name.is_empty() {
                return Err(invalid("[[roles]] có role thiếu tên"));
            }
            if name == NO_ACCESS_ROLE {
                return Err(invalid(format!(
                    "`{NO_ACCESS_ROLE}` là role dự phòng của hệ thống (deny-all); không được khai báo lại"
                )));
            }
            if !seen.insert(name.to_string()) {
                return Err(invalid(format!("[[roles]] có role trùng tên `{name}`")));
            }
            // (M21.6) Nguyên tắc four-eyes kiểm ở tầng code: cấp vừa cấm là lỗi cấu hình,
            // không phải việc để model tự phát hiện lúc chạy.
            let granted = role.tag_set();
            for forbidden in &role.forbid_tags {
                let forbidden = forbidden.trim();
                if granted.contains(forbidden) {
                    return Err(invalid(format!(
                        "role `{name}` vừa được cấp tag `{forbidden}` vừa khai báo nó trong forbid_tags — vi phạm nguyên tắc four-eyes"
                    )));
                }
            }
            // (M41/D38.1) Tách biệt nghĩa vụ kế toán: role ghi sổ không được đồng thời
            // đọc/ghi code hay đụng hạ tầng — một agent vừa sửa code vừa ghi sổ thì
            // không ai kiểm soát được bút toán do ai tạo. Role giữ `*`
            // (administrator) là ngoại lệ có chủ đích: giữ mọi quyền theo định nghĩa.
            if granted.contains(FINANCE_WRITE_TAG) && !granted.contains(WILDCARD_TAG) {
                for conflict in [DEV_WRITE_TAG, INFRA_SCAN_TAG, INFRA_READ_TAG] {
                    if granted.contains(conflict) {
                        return Err(invalid(format!(
                            "role `{name}` vừa có `finance-write` vừa có `{conflict}` — sổ kế toán \
                             phải do role chuyên trách ghi, tách biệt với code/hạ tầng (D38.1)"
                        )));
                    }
                }
            }
            // (M42/D39.1) Tách biệt nghĩa vụ pháp lý: role soạn hồ sơ/văn bản pháp
            // lý không được đồng thời ghi sổ, sửa code hay đụng hạ tầng — văn bản
            // do agent soạn phải truy được nguồn gốc, không lẫn với người ghi sổ.
            // Role giữ `*` (administrator) là ngoại lệ có chủ đích.
            if granted.contains(LEGAL_DRAFT_TAG) && !granted.contains(WILDCARD_TAG) {
                for conflict in [
                    FINANCE_WRITE_TAG,
                    DEV_WRITE_TAG,
                    INFRA_SCAN_TAG,
                    INFRA_READ_TAG,
                ] {
                    if granted.contains(conflict) {
                        return Err(invalid(format!(
                            "role `{name}` vừa có `legal-draft` vừa có `{conflict}` — hồ sơ pháp \
                             lý phải do role chuyên trách ghi, tách biệt với sổ/code/hạ tầng (D39.1)"
                        )));
                    }
                }
            }
            // (D40) Tách biệt nghĩa vụ CRM: role ghi danh bạ/tương tác không được
            // đồng thời sửa code hay đụng hạ tầng — dữ liệu CRM do role chuyên trách
            // ghi, truy được nguồn gốc, không lẫn với người sửa code. Role giữ `*`
            // (administrator) là ngoại lệ có chủ đích.
            if granted.contains(CRM_WRITE_TAG) && !granted.contains(WILDCARD_TAG) {
                for conflict in [DEV_WRITE_TAG, INFRA_READ_TAG, INFRA_SCAN_TAG] {
                    if granted.contains(conflict) {
                        return Err(invalid(format!(
                            "role `{name}` vừa có `crm-write` vừa có `{conflict}` — danh bạ CRM \
                             phải do role chuyên trách ghi, tách biệt với code/hạ tầng (D40)"
                        )));
                    }
                }
            }
            if role
                .context_budget_tokens
                .is_some_and(|value| value < 1_000)
            {
                return Err(invalid(format!(
                    "role `{name}`.context_budget_tokens tối thiểu 1000"
                )));
            }
            // (M40/D37) Model chuyên trách: provider phải trùng profile có thật,
            // model phải nằm trong allowed_models của profile đó — chặn lúc khởi động
            // thay vì để run im lặng rơi về provider toàn cục.
            for (field, value) in [("provider", &role.provider), ("model", &role.model)] {
                if value.as_deref().is_some_and(|v| v.trim().is_empty()) {
                    return Err(invalid(format!(
                        "role `{name}`.{field} rỗng — bỏ hẳn trường hoặc đặt giá trị rõ ràng"
                    )));
                }
            }
            if role.provider.is_some() || role.model.is_some() {
                let profile_name = role
                    .provider
                    .as_deref()
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .unwrap_or(DEFAULT_PROFILE_NAME);
                let profile = if profile_name == DEFAULT_PROFILE_NAME {
                    Some(self.llm.as_profile())
                } else {
                    self.llm.profile(profile_name)
                };
                let Some(profile) = profile else {
                    return Err(invalid(format!(
                        "role `{name}`.provider trỏ tới profile `{profile_name}` không tồn tại trong [[llm.providers]]"
                    )));
                };
                if let Some(model) = role
                    .model
                    .as_deref()
                    .map(str::trim)
                    .filter(|m| !m.is_empty())
                    .filter(|m| {
                        !profile
                            .effective_allowed_models()
                            .iter()
                            .any(|allowed| allowed == m)
                    })
                {
                    return Err(invalid(format!(
                        "role `{name}`.model `{model}` không nằm trong allowed_models của profile `{profile_name}`"
                    )));
                }
            }
            // (M24) Danh sách trắng phải chứa ít nhất một tag mà role thực sự được cấp,
            // nếu không thì role đó bị chặn khỏi MỌI tool (kể cả untagged) mà không ai
            // hỏi — cấu hình im lặng, rất dễ quên.
            let allowed = role.allowed_tag_set();
            if !allowed.is_empty() && !allowed.iter().any(|tag| granted.contains(tag)) {
                return Err(invalid(format!(
                    "role `{name}` khai allowed_tool_tags nhưng tool_tags không chứa tag nào \
                     trong đó — role sẽ không thấy tool nào"
                )));
            }
            // Wildcard `*` trong danh sách trắng là mâu thuẫn: nó đã là "mọi quyền" ở
            // `tool_tags`, thêm vào đây chỉ làm mờ ý nghĩa.
            if allowed.iter().any(|tag| tag == WILDCARD_TAG) {
                return Err(invalid(format!(
                    "role `{name}`: không cần `{WILDCARD_TAG}` trong allowed_tool_tags — \
                     tag đó đã bỏ qua danh sách trắng; bỏ hẳn trường này nếu không giới hạn"
                )));
            }
        }
        for (user, role) in &self.agent.user_roles {
            if self.role(role).is_none() {
                return Err(invalid(format!(
                    "agent.user_roles[`{user}`] trỏ tới role `{role}` không tồn tại trong [[roles]]"
                )));
            }
        }
        Ok(())
    }
}
impl Config {
    /// Kiểm tra `[[projects]]` (M21.1).
    pub(super) fn validate_projects(&self) -> Result<(), ConfigError> {
        let mut seen = BTreeSet::new();
        for project in &self.projects {
            let name = project.name.trim();
            if name.is_empty() {
                return Err(invalid("[[projects]] có project thiếu tên"));
            }
            if name == DEFAULT_PROJECT {
                return Err(invalid(format!(
                    "`{DEFAULT_PROJECT}` là project dự phòng ánh xạ tới agent.workspace; không khai báo lại"
                )));
            }
            if !seen.insert(name.to_string()) {
                return Err(invalid(format!(
                    "[[projects]] có project trùng tên `{name}`"
                )));
            }
        }
        Ok(())
    }
}
impl Config {
    /// Kiểm tra `[agent]`, `[tools]`, `[llm]`, `[security]`.
    pub(super) fn validate_core(&mut self) -> Result<(), ConfigError> {
        if !(1..=1000).contains(&self.agent.max_steps) {
            return Err(invalid(format!(
                "agent.max_steps phải trong 1..=1000 (đang là {})",
                self.agent.max_steps
            )));
        }
        if self.agent.context_budget_tokens < 1_000 {
            return Err(invalid(format!(
                "agent.context_budget_tokens quá nhỏ ({}); tối thiểu 1000",
                self.agent.context_budget_tokens
            )));
        }
        if self.agent.timezone.trim().is_empty() {
            return Err(invalid(
                "agent.timezone rỗng — cần tên múi giờ IANA, ví dụ `Asia/Ho_Chi_Minh`",
            ));
        }
        if self.agent.allowed_users.is_empty() {
            return Err(invalid(
                "agent.allowed_users rỗng — sẽ không ai dùng được agent",
            ));
        }

        for group in &self.tools.enabled {
            if !KNOWN_TOOL_GROUPS.contains(&group.as_str()) {
                return Err(invalid(format!(
                    "tools.enabled chứa `{group}` không hợp lệ; chỉ nhận: {}",
                    KNOWN_TOOL_GROUPS.join(", ")
                )));
            }
        }

        let web_enabled = self.tools.enabled.iter().any(|group| group == "web");
        let web_search = &self.tools.web_search;
        if web_enabled
            && web_search.provider.requires_api_key()
            && web_search.api_key_env.trim().is_empty()
        {
            return Err(invalid(
                "tools.web_search.api_key_env rỗng — cần TÊN biến môi trường chứa API key",
            ));
        }
        if web_enabled && let Some(base_url) = web_search.base_url.as_deref() {
            validate_http_url("tools.web_search.base_url", base_url)?;
        }
        if web_enabled
            && web_search.provider == WebSearchProvider::Searxng
            && web_search.base_url.is_none()
        {
            return Err(invalid(
                "tools.web_search.provider = searxng cần tools.web_search.base_url",
            ));
        }
        if self.learning.min_tool_calls == 0 {
            return Err(invalid("learning.min_tool_calls phải > 0"));
        }
        if self.learning.proposal_interval_minutes == 0 {
            return Err(invalid("learning.proposal_interval_minutes phải > 0"));
        }

        if self.llm.model.trim().is_empty() {
            return Err(invalid("llm.model rỗng"));
        }
        if !self
            .llm
            .effective_allowed_models()
            .iter()
            .any(|m| m == &self.llm.model)
        {
            return Err(invalid(format!(
                "llm.model `{}` không nằm trong llm.allowed_models",
                self.llm.model
            )));
        }
        if self.llm.api_key_env.trim().is_empty() {
            return Err(invalid(
                "llm.api_key_env rỗng — cần TÊN biến môi trường chứa API key",
            ));
        }
        if !(1..=1_000_000).contains(&self.llm.max_tokens) {
            return Err(invalid(format!(
                "llm.max_tokens phải trong 1..=1000000 (đang là {})",
                self.llm.max_tokens
            )));
        }
        if let Some(base_url) = self.llm.base_url.as_deref() {
            validate_http_url("llm.base_url", base_url)?;
        }
        self.validate_embedding()?;
        let mut seen_profiles = std::collections::HashSet::new();
        for profile in &self.llm.providers {
            let name = profile.name.trim();
            if name.is_empty() {
                return Err(invalid("llm.providers có profile với name rỗng"));
            }
            if name == DEFAULT_PROFILE_NAME {
                return Err(invalid(
                    "llm.providers không được dùng name `default` — tên này dành cho profile ngầm định",
                ));
            }
            if !seen_profiles.insert(name.to_string()) {
                return Err(invalid(format!("llm.providers có name `{name}` bị trùng")));
            }
            if profile.model.trim().is_empty() {
                return Err(invalid(format!("llm.providers.{name}.model rỗng")));
            }
            if !profile
                .effective_allowed_models()
                .iter()
                .any(|m| m == &profile.model)
            {
                return Err(invalid(format!(
                    "llm.providers.{name}.model `{}` không nằm trong allowed_models của profile",
                    profile.model
                )));
            }
            if !(1..=1_000_000).contains(&profile.max_tokens) {
                return Err(invalid(format!(
                    "llm.providers.{name}.max_tokens phải trong 1..=1000000 (đang là {})",
                    profile.max_tokens
                )));
            }
            if let Some(base_url) = profile.base_url.as_deref() {
                validate_http_url(&format!("llm.providers.{name}.base_url"), base_url)?;
            }
        }

        // `[llm].fallback_profiles`: mỗi tên phải là profile khai báo (hoặc "default"),
        // không trùng lặp — sai tên là lỗi cấu hình lúc khởi động, không phải lúc 3h sáng.
        let mut seen_fallbacks = std::collections::HashSet::new();
        for name in &self.llm.fallback_profiles {
            let name = name.trim();
            if name.is_empty() {
                return Err(invalid("llm.fallback_profiles có tên rỗng"));
            }
            if name != DEFAULT_PROFILE_NAME
                && !self
                    .llm
                    .providers
                    .iter()
                    .any(|profile| profile.name == name)
            {
                return Err(invalid(format!(
                    "llm.fallback_profiles có tên `{name}` không trùng profile nào trong [[llm.providers]]"
                )));
            }
            if !seen_fallbacks.insert(name.to_string()) {
                return Err(invalid(format!(
                    "llm.fallback_profiles có tên `{name}` bị trùng"
                )));
            }
        }
        if let Some(small) = self.llm.small_model.as_deref()
            && small.trim().is_empty()
        {
            return Err(invalid("llm.small_model rỗng — bỏ hẳn hoặc đặt tên model"));
        }
        if let Some(effort) = self.llm.reasoning_effort.as_deref()
            && !matches!(effort, "low" | "medium" | "high")
        {
            return Err(invalid(format!(
                "llm.reasoning_effort `{effort}` không hợp lệ — chỉ nhận: low, medium, high"
            )));
        }

        if self.security.daily_token_budget == 0 {
            return Err(invalid("security.daily_token_budget phải > 0"));
        }
        if !(10..=3600).contains(&self.security.confirm_timeout_seconds) {
            return Err(invalid(format!(
                "security.confirm_timeout_seconds phải trong 10..=3600 giây (đang là {}) — \
                 hết giờ confirm coi như DENY",
                self.security.confirm_timeout_seconds
            )));
        }
        let sandbox = &self.security.sandbox;
        if sandbox.image.trim().is_empty() {
            return Err(invalid("security.sandbox.image rỗng"));
        }
        if sandbox.memory.trim().is_empty() {
            return Err(invalid("security.sandbox.memory rỗng — ví dụ `512m`"));
        }
        // NaN cũng phải bị từ chối (vì vậy không dùng `!(cpus > 0.0)` — clippy::neg_cmp_op_on_partial_ord).
        if sandbox.cpus <= 0.0 || !sandbox.cpus.is_finite() {
            return Err(invalid(format!(
                "security.sandbox.cpus phải là số hữu hạn > 0 (đang là {})",
                sandbox.cpus
            )));
        }
        if sandbox.timeout_seconds == 0 {
            return Err(invalid("security.sandbox.timeout_seconds phải > 0"));
        }
        if sandbox.mode == SandboxMode::Host && sandbox.host_allow_programs.is_empty() {
            tracing::warn!(
                "security.sandbox.mode = \"host\": mọi lệnh shell sẽ bị coi là Dangerous (agents.md mục 15.2) — đặt host_allow_programs để whitelist các lệnh chạy thẳng (Q8)"
            );
        }

        Ok(())
    }
}
impl Config {
    /// Kiểm tra `[web]`, `[telegram]`, `[[mcp_servers]]`.
    pub(super) fn validate_web_and_channels(&mut self) -> Result<(), ConfigError> {
        let origin = self.web.public_origin.trim_end_matches('/').to_string();
        validate_http_url("web.public_origin", &origin)?;
        self.web.public_origin = origin;

        if !self.web.bind.ip().is_loopback() && !self.web.allow_remote {
            return Err(invalid(format!(
                "web.bind = `{}` không phải loopback nhưng web.allow_remote = false (agents.md mục 15.7)",
                self.web.bind
            )));
        }
        if self.web.bind.ip().is_loopback() && self.web.allow_remote {
            tracing::warn!(
                "web.allow_remote = true nhưng web.bind vẫn là loopback — kiểm tra lại reverse proxy/Tailscale"
            );
        }
        if self.web.session_ttl_hours == 0 {
            return Err(invalid("web.session_ttl_hours phải > 0"));
        }
        if self
            .web
            .ui_dir
            .as_ref()
            .is_some_and(|ui_dir| ui_dir.as_os_str().is_empty())
        {
            return Err(invalid(
                "web.ui_dir rỗng — xoá hẳn mục này để dùng bản UI nhúng trong binary",
            ));
        }
        if self.web.trust_proxy {
            tracing::warn!(
                "web.trust_proxy = true: chỉ dùng khi Bean nằm sau reverse proxy tin cậy (D4.3)"
            );
        }

        if self.telegram.enabled {
            if self.telegram.allowed_user_ids.is_empty() {
                return Err(invalid(
                    "telegram.enabled = true nhưng telegram.allowed_user_ids rỗng — allowlist là bắt buộc (mục 13)",
                ));
            }
            for user_id in &self.telegram.allowed_user_ids {
                let identity = format!("telegram:{user_id}");
                if !self
                    .agent
                    .allowed_users
                    .iter()
                    .any(|allowed| allowed == &identity)
                {
                    return Err(invalid(format!(
                        "telegram user {user_id} phải có `{identity}` trong agent.allowed_users để Router cho phép"
                    )));
                }
            }
            if self.telegram.token_env.trim().is_empty() {
                return Err(invalid(
                    "telegram.token_env rỗng — cần TÊN biến môi trường chứa bot token",
                ));
            }
            if self.telegram.rate_limit_per_minute == 0 {
                return Err(invalid("telegram.rate_limit_per_minute phải > 0"));
            }
        }

        let mut names = BTreeSet::new();
        for server in &self.mcp_servers {
            if !is_valid_mcp_name(&server.name) {
                return Err(invalid(format!(
                    "mcp_servers[].name `{}` không hợp lệ — chỉ dùng chữ, số, `_`, `-` (vì trở thành tiền tố tên tool)",
                    server.name
                )));
            }
            if !names.insert(server.name.as_str()) {
                return Err(invalid(format!(
                    "mcp_servers có tên trùng: `{}`",
                    server.name
                )));
            }
            if server.command.trim().is_empty() {
                return Err(invalid(format!(
                    "mcp_servers `{}`: command rỗng",
                    server.name
                )));
            }
        }

        Ok(())
    }
}
impl Config {
    /// Chuẩn hoá đường dẫn (`~` → `$HOME`) sau cùng, để các bước kiểm tra phía trên
    /// luôn so sánh trên giá trị người dùng đã viết.
    pub(super) fn validate_paths(&mut self) -> Result<(), ConfigError> {
        if self.data.dir.as_os_str().is_empty() {
            return Err(invalid("data.dir rỗng"));
        }
        if self.agent.workspace.as_os_str().is_empty() {
            return Err(invalid("agent.workspace rỗng"));
        }
        self.agent.workspace = expand_tilde(&self.agent.workspace)?;
        self.data.dir = expand_tilde(&self.data.dir)?;
        // M29: `secrets.env` nằm trong `data.dir` — nếu `data.dir` nằm trong (hoặc trùng)
        // workspace thì tool `read_file`/`grep`/`glob` của agent đọc được plaintext key.
        // `Path::starts_with` so theo component nên không bị lừa bằng `bean-data` vs `bean`.
        if self.data.dir.starts_with(&self.agent.workspace) {
            return Err(invalid(
                "data.dir nằm trong (hoặc trùng) agent.workspace — agent đọc được secrets.env; hãy tách hai thư mục",
            ));
        }
        if let Some(ui_dir) = self.web.ui_dir.as_ref() {
            self.web.ui_dir = Some(expand_tilde(ui_dir)?);
        }
        Ok(())
    }
}

impl Config {
    /// Kiểm tra `[[hooks]]` — hook chạy trên host nên lệnh và timeout phải có nghĩa
    /// ngay từ lúc nạp cấu hình (regex matcher lỗi biên dịch thì xử lý lúc runtime:
    /// warn + bỏ qua, không phá khởi động — kiểu skills loader).
    pub(super) fn validate_hooks(&mut self) -> Result<(), ConfigError> {
        for (index, hook) in self.hooks.iter().enumerate() {
            if hook.command.trim().is_empty() {
                return Err(invalid(format!(
                    "hooks[{index}].command rỗng — hook không có gì để chạy"
                )));
            }
            if !(1..=MAX_HOOK_TIMEOUT_SECONDS).contains(&hook.timeout_seconds) {
                return Err(invalid(format!(
                    "hooks[{index}].timeout_seconds phải trong 1..={MAX_HOOK_TIMEOUT_SECONDS} (đang là {})",
                    hook.timeout_seconds
                )));
            }
        }
        Ok(())
    }
}
