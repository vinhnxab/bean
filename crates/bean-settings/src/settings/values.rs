use super::*;
use bean_types::config::Config;
fn search_provider_str(provider: bean_types::config::WebSearchProvider) -> &'static str {
    use bean_types::config::WebSearchProvider;
    match provider {
        WebSearchProvider::Tavily => "tavily",
        WebSearchProvider::Brave => "brave",
        WebSearchProvider::Searxng => "searxng",
    }
}

/// Giá trị của một khoá đọc từ `Config` (đã gộp state) — bảng và hàm này phải khớp
/// nhau: mọi dòng trong [`SETTINGS`] phải có nhánh ở đây (test bảng kiểm tra).
/// Công khai cho web so sánh giá trị **đang chạy** với giá trị đĩa để tính cờ
/// `pending` restart trung thực (`GET /api/settings`).
pub fn value_from_config(config: &Config, entry: &SettingEntry) -> String {
    match entry.path {
        // ---- [llm] ----
        "llm.model" => config.llm.model.clone(),
        "llm.provider" => config.llm.provider.as_str().to_string(),
        "llm.max_tokens" => config.llm.max_tokens.to_string(),
        "llm.base_url" => config.llm.base_url.clone().unwrap_or_default(),
        "llm.allowed_models" => format!("[{}]", config.llm.allowed_models.join(", ")),
        "llm.api_key_env" => config.llm.api_key_env.clone(),
        "llm.fallback_profiles" => format!("[{}]", config.llm.fallback_profiles.join(", ")),
        "llm.small_model" => config.llm.small_model.clone().unwrap_or_default(),
        "llm.prompt_cache" => config.llm.prompt_cache.to_string(),
        "llm.model_daily_token_budget" => config
            .llm
            .model_daily_token_budget
            .map_or_else(|| "0".to_string(), |v| v.to_string()),
        // ---- [tools] ----
        "tools.enabled" => format!("[{}]", config.tools.enabled.join(", ")),
        "tools.web_search.provider" => {
            search_provider_str(config.tools.web_search.provider).to_string()
        }
        "tools.web_search.base_url" => config.tools.web_search.base_url.clone().unwrap_or_default(),
        "tools.web_search.api_key_env" => config.tools.web_search.api_key_env.clone(),
        // ---- [telegram] ----
        "telegram.enabled" => config.telegram.enabled.to_string(),
        "telegram.token_env" => config.telegram.token_env.clone(),
        "telegram.allowed_user_ids" => {
            let rendered: Vec<String> = config
                .telegram
                .allowed_user_ids
                .iter()
                .map(i64::to_string)
                .collect();
            format!("[{}]", rendered.join(", "))
        }
        "telegram.rate_limit_per_minute" => config.telegram.rate_limit_per_minute.to_string(),
        // ---- [agent] / [data] ----
        "agent.timezone" => config.agent.timezone.clone(),
        "agent.max_steps" => config.agent.max_steps.to_string(),
        "agent.parallel_safe_tools" => config.agent.parallel_safe_tools.to_string(),
        "agent.context_budget_tokens" => config.agent.context_budget_tokens.to_string(),
        "agent.allowed_users" => format!("[{}]", config.agent.allowed_users.join(", ")),
        "agent.workspace" => config.agent.workspace.display().to_string(),
        "data.dir" => config.data.dir.display().to_string(),
        // ---- [security] ----
        "security.daily_token_budget" => config.security.daily_token_budget.to_string(),
        "security.tool_timeout_seconds" => config.security.tool_timeout_seconds.to_string(),
        "security.sandbox.mode" => config.security.sandbox.mode.as_str().to_string(),
        "security.sandbox.image" => config.security.sandbox.image.clone(),
        "security.sandbox.network" => config.security.sandbox.network.to_string(),
        "security.sandbox.memory" => config.security.sandbox.memory.clone(),
        "security.sandbox.cpus" => config.security.sandbox.cpus.to_string(),
        "security.sandbox.pids_limit" => config.security.sandbox.pids_limit.to_string(),
        "security.sandbox.timeout_seconds" => config.security.sandbox.timeout_seconds.to_string(),
        // ---- [learning] ----
        "learning.enabled" => config.learning.enabled.to_string(),
        "learning.min_tool_calls" => config.learning.min_tool_calls.to_string(),
        "learning.proposal_interval_minutes" => {
            config.learning.proposal_interval_minutes.to_string()
        }
        // ---- [voice] ----
        "voice.enabled" => config.voice.enabled.to_string(),
        "voice.provider" => config.voice.provider.as_str().to_string(),
        "voice.language" => config.voice.language.clone(),
        "voice.tts_voice_id" => config.voice.tts_voice_id.clone(),
        "voice.tts_voice_vi" => config.voice.tts_voice_vi.clone().unwrap_or_default(),
        "voice.api_key_env" => config.voice.api_key_env.clone(),
        "voice.api_base_url" => config.voice.api_base_url.clone(),
        "voice.stt_model" => config.voice.stt_model.clone(),
        "voice.tts_model" => config.voice.tts_model.clone(),
        "voice.max_speak_chars" => config.voice.max_speak_chars.to_string(),
        "voice.timeout_seconds" => config.voice.timeout_seconds.to_string(),
        "voice.fallback_voice_id" => config.voice.fallback_voice_id.clone().unwrap_or_default(),
        "voice.whisper_command" => config.voice.whisper_command.clone(),
        "voice.whisper_model" => config.voice.whisper_model.clone(),
        "voice.piper_command" => config.voice.piper_command.clone(),
        "voice.piper_model" => config.voice.piper_model.clone(),
        // ---- [web] ----
        "web.enabled" => config.web.enabled.to_string(),
        "web.bind" => config.web.bind.to_string(),
        "web.public_origin" => config.web.public_origin.clone(),
        "web.allow_remote" => config.web.allow_remote.to_string(),
        "web.trust_proxy" => config.web.trust_proxy.to_string(),
        "web.session_ttl_hours" => config.web.session_ttl_hours.to_string(),
        // ---- [browser] / [qa] ----
        "browser.enabled" => config.browser.enabled.to_string(),
        "browser.executable_path" => config.browser.executable_path.clone(),
        "browser.allowed_origins" => {
            format!("[{}]", config.browser.allowed_origins.join(", "))
        }
        "qa.enabled" => config.qa.enabled.to_string(),
        // Bất biến: test `every_schema_entry_has_a_value_branch` bắt nhánh thiếu.
        _ => format!("<không có nhánh: {}>", entry.path),
    }
}
