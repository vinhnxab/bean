//! Định dạng file legacy `llm-state.json` (đã thay bởi [`super::settings_state`]).
//!
//! `llm-state.json` từng lưu profile/model LLM đang dùng qua restart. Từ M29, lựa
//! chọn đó nằm trong `settings-state.json` (gộp LLM + voice). Struct [`LlmState`]
//! còn được giữ chỉ để [`SettingsState::migrate_from_legacy`] đọc file cũ và gộp
//! vào file mới; sau migration file cũ bị xoá. Không có đường ghi mới nào tạo
//! `llm-state.json`.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Tên file trạng thái trong `data.dir`.
pub const LLM_STATE_FILE: &str = "llm-state.json";

/// Lựa chọn profile + model đang có hiệu lực, persist qua restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LlmState {
    /// Tên profile (`"default"` = profile ngầm định từ `[llm]`).
    pub profile: String,
    /// Model đang dùng.
    pub model: String,
}

impl LlmState {
    /// Đọc state; file chưa tồn tại ⇒ `None` (không phải lỗi — lần chạy đầu).
    /// File hỏng ⇒ warn + `None`: mất lựa chọn là chấp nhận được, chặn khởi động thì không.
    #[must_use]
    pub fn load(path: &Path) -> Option<Self> {
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                tracing::warn!(path = %path.display(), error = %error, "Cannot read legacy LLM state");
                return None;
            }
        };
        match serde_json::from_str::<Self>(&raw) {
            Ok(state) => Some(state),
            Err(error) => {
                tracing::warn!(path = %path.display(), error = %error, "Ignoring invalid legacy LLM state");
                None
            }
        }
    }

    /// Ghi state atomically (tmp + rename) với quyền `0600` trên unix.
    ///
    /// # Errors
    /// [`std::io::Error`] khi không tạo được thư mục/ghi file.
    pub fn save(path: &Path, state: &Self) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let raw = serde_json::to_string(state)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, raw.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        // Rename trong cùng filesystem là atomic — không có lúc nào file ở trạng thái nửa vời.
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}
