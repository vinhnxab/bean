//! Kiểm tra `[embedding]` (M34) — tách khỏi `validate.rs` theo ranh giới section
//! `bean.toml` (trần 600 dòng được test kiến trúc đo thật).

use super::error::invalid;
use super::llm::DEFAULT_EMBEDDING_DIMENSIONS;
use super::validators::validate_http_url;
use super::{Config, ConfigError};

impl Config {
    /// Chỉ kiểm khi bật: endpoint, chiều vector phải khớp cột DB cứng ở migration,
    /// và biến key không được dùng chung với credential khác (mục 15.6).
    pub(super) fn validate_embedding(&self) -> Result<(), ConfigError> {
        let embedding = &self.embedding;
        if !embedding.enabled {
            return Ok(());
        }
        validate_http_url("embedding.base_url", &embedding.base_url)?;
        if embedding.model.trim().is_empty() {
            return Err(invalid("embedding.model rỗng"));
        }
        if embedding.api_key_env.trim().is_empty() {
            return Err(invalid(
                "embedding.api_key_env rỗng — cần TÊN biến môi trường chứa API key",
            ));
        }
        if embedding.dimensions != DEFAULT_EMBEDDING_DIMENSIONS {
            return Err(invalid(format!(
                "embedding.dimensions = {} nhưng cột DB cứng vector({DEFAULT_EMBEDDING_DIMENSIONS}) — \
                 model khác chiều cần migration mới (D31.2)",
                embedding.dimensions
            )));
        }
        if embedding.max_text_chars < 64 {
            return Err(invalid(
                "embedding.max_text_chars quá nhỏ (< 64) — mất hết ngữ cảnh khi nhúng",
            ));
        }
        // Mỗi credential dùng biến riêng (mục 15.6) — không dùng lại biến của LLM,
        // web search hay Telegram để tránh một key lộ ảnh hưởng nhiều đường.
        let mut other_envs = std::collections::BTreeSet::new();
        other_envs.insert(self.llm.api_key_env.trim());
        other_envs.insert(self.tools.web_search.api_key_env.trim());
        other_envs.insert(self.telegram.token_env.trim());
        if other_envs.contains(embedding.api_key_env.trim()) {
            return Err(invalid(format!(
                "embedding.api_key_env `{}` trùng biến của credential khác — mỗi credential dùng biến riêng (mục 15.6)",
                embedding.api_key_env.trim()
            )));
        }
        Ok(())
    }
}
