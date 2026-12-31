//! Định dạng file legacy `voice-state.json` (đã thay bởi [`super::settings_state`]).
//!
//! `voice-state.json` từng lưu bật/tắt voice + lựa chọn provider/ngôn ngữ/key từ UI.
//! Từ M29, các lựa chọn đó nằm trong `settings-state.json` (gộp LLM + voice), còn
//! key ElevenLabs chuyển sang `secrets.env`. Struct [`VoiceState`] còn được giữ chỉ
//! để [`SettingsState::migrate_from_legacy`] đọc file cũ và gộp vào file mới, và
//! cho `bean secret remove` dọn key sót trong file cũ; sau migration file cũ bị xoá.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::*;

/// Tên file trạng thái trong `data.dir`.
pub const VOICE_STATE_FILE: &str = "voice-state.json";

/// Trạng thái runtime của voice, persist qua restart.
///
/// Ngoài `enabled` (M27), lưu thêm lựa chọn nhà cung cấp/ngôn ngữ/API key mà người
/// dùng đặt từ UI (`PATCH /api/voice`) — mọi trường đều optional: `None` = giữ seed
/// từ `bean.toml`. File chứa API key nên `save` luôn đặt quyền `0600`.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceState {
    /// `true` = mic push-to-talk hiện trong UI, STT/TTS nhận request; `false` = ngược lại.
    pub enabled: bool,
    /// Nhà cung cấp STT/TTS người dùng chọn; `None` = giữ seed `[voice].provider`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<SpeechProviderKind>,
    /// Ngôn ngữ STT/TTS (ISO, vd `vi`); `None` = giữ seed `[voice].language`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// API key chế độ `api` (ưu tiên hơn `api_key_env`); `None` = resolve từ env.
    /// **Không bao giờ in qua `Debug`** — impl thủ công bên dưới đã che.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Voice ID TTS mặc định (tiếng Anh + fallback) đặt từ UI; `None` = giữ seed
    /// `bean.toml`. Không phải secret nên được in qua `Debug` bình thường.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts_voice_id: Option<String>,
    /// Voice ID TTS cho văn bản tiếng Việt đặt từ UI; `None` = giữ seed `bean.toml`
    /// (văn bản tiếng Việt sẽ dùng giọng mặc định).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts_voice_vi: Option<String>,
}

// Derive `Debug` sẽ in key nguyên vẹn khi ai đó log state — impl thủ công chỉ trả
// độ dài dạng `Some(48 ký tự)` để debug vẫn biết key đã có hay chưa.
impl std::fmt::Debug for VoiceState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceState")
            .field("enabled", &self.enabled)
            .field("provider", &self.provider)
            .field("language", &self.language)
            .field(
                "api_key",
                &self
                    .api_key
                    .as_ref()
                    .map(|key| format!("{} ký tự", key.chars().count())),
            )
            .finish()
    }
}

impl VoiceState {
    /// Đọc state; file chưa tồn tại ⇒ `None` (không phải lỗi — lần chạy đầu).
    /// File hỏng ⇒ warn + `None`: mất toggle là chấp nhận được, chặn khởi động thì không.
    #[must_use]
    pub fn load(path: &Path) -> Option<Self> {
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                tracing::warn!(path = %path.display(), error = %error, "Cannot read legacy voice state");
                return None;
            }
        };
        match serde_json::from_str::<Self>(&raw) {
            Ok(state) => Some(state),
            Err(error) => {
                tracing::warn!(path = %path.display(), error = %error, "Ignoring invalid legacy voice state");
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

/// Đường dẫn file legacy từ `data.dir` (chỉ phục vụ test).
#[cfg(test)]
fn state_path(data_dir: &std::path::Path) -> std::path::PathBuf {
    data_dir.join(VOICE_STATE_FILE)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn temp_dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    /// State tối giản (chỉ `enabled`) — hình dạng file cũ trước khi mở rộng.
    fn state(enabled: bool) -> VoiceState {
        VoiceState {
            enabled,
            provider: None,
            language: None,
            api_key: None,
            tts_voice_id: None,
            tts_voice_vi: None,
        }
    }

    #[test]
    fn roundtrip_save_load() {
        let dir = temp_dir();
        let path = state_path(dir.path());
        VoiceState::save(&path, &state(false)).unwrap();
        assert_eq!(VoiceState::load(&path), Some(state(false)));

        VoiceState::save(&path, &state(true)).unwrap();
        assert_eq!(VoiceState::load(&path), Some(state(true)));
    }

    #[test]
    fn roundtrip_keeps_provider_language_and_key() {
        let dir = temp_dir();
        let path = state_path(dir.path());
        let saved = VoiceState {
            enabled: true,
            provider: Some(SpeechProviderKind::Api),
            language: Some("vi".into()),
            api_key: Some("sk-secret-key-abcd".into()),
            tts_voice_id: Some("cgSgspJ2msm6clMCkdW9".into()),
            tts_voice_vi: Some("CQAD6iKxS73fEAGjSwt5".into()),
        };
        VoiceState::save(&path, &saved).unwrap();
        assert_eq!(VoiceState::load(&path).as_ref(), Some(&saved));
    }

    #[test]
    fn legacy_file_with_only_enabled_still_loads() {
        let dir = temp_dir();
        let path = state_path(dir.path());
        std::fs::write(&path, r#"{"enabled":true}"#).unwrap();
        assert_eq!(VoiceState::load(&path), Some(state(true)));
    }

    #[test]
    fn save_sets_owner_only_permissions() {
        let dir = temp_dir();
        let path = state_path(dir.path());
        VoiceState::save(
            &path,
            &VoiceState {
                enabled: false,
                provider: Some(SpeechProviderKind::Api),
                language: None,
                api_key: Some("sk-x".into()),
                tts_voice_id: None,
                tts_voice_vi: None,
            },
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "file chứa key phải là 0600");
        }
    }

    #[test]
    fn debug_never_shows_api_key() {
        let with_key = VoiceState {
            enabled: true,
            provider: Some(SpeechProviderKind::Api),
            language: None,
            api_key: Some("sk-never-leak-please".into()),
            tts_voice_id: None,
            tts_voice_vi: None,
        };
        let rendered = format!("{with_key:?}");
        assert!(!rendered.contains("sk-never-leak-please"), "{rendered}");
        // Độ dài kỳ vọng tính từ chính key để không lệch khi sửa chuỗi sample.
        let expected = format!("{} ký tự", "sk-never-leak-please".chars().count());
        assert!(rendered.contains(&expected), "{rendered}");
    }

    #[test]
    fn load_missing_file_is_none() {
        let dir = temp_dir();
        assert_eq!(VoiceState::load(&state_path(dir.path())), None);
    }

    #[test]
    fn load_corrupt_file_is_none() {
        let dir = temp_dir();
        let path = state_path(dir.path());
        std::fs::write(&path, "{không phải json").unwrap();
        assert_eq!(VoiceState::load(&path), None);
    }

    // Lưu ý: hành vi "áp state vào config" (apply_to_config) đã chuyển sang
    // `SettingsState::apply_to_config` (gộp LLM + voice) — test nằm ở
    // `settings_state.rs`, gồm cả case voice_enabled bị từ chối khi thiếu cấu hình.
}
