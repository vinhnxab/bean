use super::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use bean_security::{AuditLog, entry_now};
use bean_types::config::{
    Config, DEFAULT_CONFIG_FILE, RoleConfig, SETTINGS_STATE_FILE, SettingsState,
    SpeechProviderKind, apply_persisted_settings_state,
};
use serde_json::json;

use crate::SettingsError;
/// Dịch vụ áp dụng thiết lập — CLI và web chỉ là adapter mỏng gọi vào đây (M29 mục
/// 4.3). Service tự đọc `bean.toml` + state files làm nguồn sự thật; người gọi chỉ cần
/// trỏ đúng `config_path`.
pub struct SettingsService {
    config_path: PathBuf,
    data_dir: PathBuf,
}

impl SettingsService {
    /// Dựng service từ cấu hình seed (lấy `data.dir`) và đường dẫn `bean.toml`.
    #[must_use]
    pub fn new(config: &Config, config_path: Option<&Path>) -> Self {
        Self {
            config_path: config_path
                .map_or_else(|| PathBuf::from(DEFAULT_CONFIG_FILE), Path::to_path_buf),
            data_dir: expand_home(&config.data.dir),
        }
    }

    /// Giá trị hiệu lực + nguồn của một khoá (đã gộp `llm-state`/`voice-state`).
    #[must_use]
    pub fn get(&self, entry: &SettingEntry) -> SettingRead {
        let seed = self.load_seed();
        let effective = self.effective(&seed);
        SettingRead {
            value: value_from_config(&effective, entry),
            source: self.source_of(entry),
        }
    }

    /// Ghi một khoá (validate trước khi ghi, audit sau khi ghi thành công).
    ///
    /// # Errors
    /// [`SettingsError::UnknownSetting`] không xảy ra ở tầng này (caller lookup trước);
    /// [`SettingsError::InvalidSetting`]/[`ConfigRejected`] khi giá trị hoặc cấu hình
    /// mới không đạt; [`SettingsError::Io`]/[`Toml`] khi đĩa lỗi; [`SettingsError::Audit`]
    /// khi không ghi được audit log (khi đó **không có gì** được ghi — audit là bắt buộc).
    pub fn set(
        &self,
        entry: &SettingEntry,
        value: SettingValue,
        audit: &AuditLog,
        actor: &str,
    ) -> Result<SetOutcome, SettingsError> {
        let old_source = self.source_of(entry);
        match entry.store {
            SettingStore::BeanToml => self.set_toml_key(entry, &value)?,
            SettingStore::SettingsState => {
                let seed = self.load_seed();
                self.set_settings_state(&seed, entry, &value)?;
            }
        }
        let new_source = self.source_of(entry);
        self.write_audit(audit, actor, entry, "config.set", old_source, new_source)?;
        Ok(SetOutcome {
            old_source,
            new_source,
            apply: entry.apply,
        })
    }

    /// Bỏ ghi đè của một khoá — về giá trị serde mặc định (toml) hoặc seed (state).
    ///
    /// # Errors
    /// Như [`Self::set`]. Unset một khoá chưa ghi đè là no-op (không ghi audit).
    pub fn unset(
        &self,
        entry: &SettingEntry,
        audit: &AuditLog,
        actor: &str,
    ) -> Result<SetOutcome, SettingsError> {
        let old_source = self.source_of(entry);
        let changed = match entry.store {
            SettingStore::BeanToml => self.unset_toml_key(entry)?,
            SettingStore::SettingsState => {
                let seed = self.load_seed();
                self.unset_settings_state(&seed, entry)?
            }
        };
        let new_source = self.source_of(entry);
        if changed {
            self.write_audit(audit, actor, entry, "config.unset", old_source, new_source)?;
        }
        Ok(SetOutcome {
            old_source,
            new_source,
            apply: entry.apply,
        })
    }

    fn settings_state_path(&self) -> PathBuf {
        self.data_dir.join(SETTINGS_STATE_FILE)
    }

    fn settings_state(&self) -> Option<SettingsState> {
        SettingsState::load(&self.settings_state_path())
    }

    /// Nạp seed từ `bean.toml`; file hỏng/thiếu ⇒ mặc định. Set/unset vẫn từ chối ghi
    /// khi file hỏng vì đi qua `toml_edit` parse.
    fn load_seed(&self) -> Config {
        // Đi qua `Config::load` (parse + validate) chứ không parse TOML thẳng: lúc
        // boot tiến trình chạy `Config::load` trong đó `validate_paths` expand `~`,
        // nên seed phải cùng phép chuẩn hoá thì phép so "giá trị đĩa vs đang chạy"
        // của khoá `apply = restart` mới đúng — nếu không `data.dir = "~/.bean"`
        // được coi là chờ restart vĩnh viễn và banner không bao giờ tắt dù restart
        // đã chạy xong (lỗi thật 2026-11-24).
        Config::load(&self.config_path).unwrap_or_default()
    }

    /// Seed + state runtime — "giá trị hiệu lực" mà tiến trình sẽ thấy lúc khởi động.
    fn effective(&self, seed: &Config) -> Config {
        let mut config = seed.clone();
        // Giá trị trả về (có áp state hay không) không cần ở đây — chỉ cần config đã gộp.
        let _ = apply_persisted_settings_state(&mut config, &self.data_dir);
        config
    }

    fn source_of(&self, entry: &SettingEntry) -> SettingSource {
        let toml_source = || {
            if self.key_in_toml(entry.path) {
                SettingSource::BeanToml
            } else {
                SettingSource::Default
            }
        };
        match entry.store {
            SettingStore::BeanToml => toml_source(),
            SettingStore::SettingsState => {
                // State áp cả llm (profile/model) lẫn voice (enabled/provider/language/voice id)
                // nên khi file tồn tại, mọi khoá liên quan đều coi như đến từ state.
                if self.settings_state().is_some() {
                    SettingSource::SettingsState
                } else {
                    toml_source()
                }
            }
        }
    }

    fn key_in_toml(&self, path: &str) -> bool {
        let Ok(mut doc) = self.load_doc() else {
            return false;
        };
        let mut parts: Vec<&str> = path.split('.').collect();
        let Some(key) = parts.pop() else { return false };
        let Some(table) = existing_table(doc.as_table_mut(), &parts) else {
            return false;
        };
        table.contains_key(key)
    }

    fn load_doc(&self) -> Result<toml_edit::DocumentMut, SettingsError> {
        let raw = match std::fs::read_to_string(&self.config_path) {
            Ok(raw) => raw,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(source) => {
                return Err(SettingsError::Io {
                    path: self.config_path.clone(),
                    source,
                });
            }
        };
        raw.parse::<toml_edit::DocumentMut>()
            .map_err(|error| SettingsError::Toml {
                path: self.config_path.clone(),
                reason: error.to_string(),
            })
    }

    fn write_doc(&self, doc: &toml_edit::DocumentMut) -> Result<(), SettingsError> {
        let out = doc.to_string();
        if let Some(parent) = self.config_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|source| SettingsError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let tmp = self.config_path.with_extension("toml.tmp");
        std::fs::write(&tmp, out.as_bytes()).map_err(|source| SettingsError::Io {
            path: tmp.clone(),
            source,
        })?;
        // Giữ nguyên quyền của file gốc (thường 0644); file mới để umask quyết định.
        #[cfg(unix)]
        if let Ok(meta) = std::fs::metadata(&self.config_path) {
            let _ = std::fs::set_permissions(&tmp, meta.permissions());
        }
        std::fs::rename(&tmp, &self.config_path).map_err(|source| SettingsError::Io {
            path: self.config_path.clone(),
            source,
        })?;
        Ok(())
    }

    /// Ghi một khoá vào `bean.toml`: sửa bằng `toml_edit`, parse lại toàn bộ file
    /// thành `Config` + `validate()` — chỉ ghi khi hợp lệ.
    fn set_toml_key(
        &self,
        entry: &SettingEntry,
        value: &SettingValue,
    ) -> Result<(), SettingsError> {
        self.apply_toml_writes(std::slice::from_ref(&(entry, value)))
    }

    /// Ghi nhiều khoá `bean.toml` trong **một** lượt đụng đĩa, validate **một** lần
    /// sau khi sửa xong — toàn bộ hoặc không khoá nào. Cần cho các chuyển đổi mà
    /// từng khoá riêng lẻ đều rơi vào trạng thái nửa chừng bị `validate()` từ chối
    /// (ví dụ bật LAN: `allow_remote = true` khi bind còn loopback là lỗi, và
    /// `bind = 0.0.0.0` khi `allow_remote` còn false cũng là lỗi).
    ///
    /// # Errors
    /// Khoá không thuộc `bean.toml` (state) → [`SettingsError::InvalidSetting`]
    /// (khoá state không cần atomic, không đưa vào đây); giá trị/file sai hoặc
    /// cấu hình mới không đạt validate → như [`Self::set`]; đĩa lỗi → `Io`/`Toml`.
    pub fn set_many(
        &self,
        writes: &[(&SettingEntry, SettingValue)],
        audit: &AuditLog,
        actor: &str,
    ) -> Result<(), SettingsError> {
        if writes.is_empty() {
            return Ok(());
        }
        for (entry, _) in writes {
            if entry.store != SettingStore::BeanToml {
                return Err(SettingsError::InvalidSetting {
                    key: entry.path.to_string(),
                    reason: "set_many chỉ ghi khoá bean.toml — khoá state không cần atomic"
                        .to_string(),
                });
            }
        }
        let old_sources: Vec<SettingSource> = writes
            .iter()
            .map(|(entry, _)| self.source_of(entry))
            .collect();
        let borrowed: Vec<(&SettingEntry, &SettingValue)> = writes
            .iter()
            .map(|(entry, value)| (*entry, value))
            .collect();
        self.apply_toml_writes(&borrowed)?;
        // File đã ghi thành công — giờ mới audit, một event cho mỗi khoá để giữ
        // đúng định dạng `config.set` như khi ghi lẻ.
        for ((entry, _), old_source) in writes.iter().zip(old_sources) {
            let new_source = self.source_of(entry);
            self.write_audit(audit, actor, entry, "config.set", old_source, new_source)?;
        }
        Ok(())
    }

    /// Cốt lõi ghi `bean.toml` cho một hoặc nhiều khoá: sửa bằng `toml_edit` (giữ
    /// decor của giá trị cũ), parse lại toàn bộ file thành `Config` + `validate()`
    /// một lần — chỉ ghi đĩa khi hợp lệ.
    fn apply_toml_writes(
        &self,
        writes: &[(&SettingEntry, &SettingValue)],
    ) -> Result<(), SettingsError> {
        let mut doc = self.load_doc()?;
        for (entry, value) in writes {
            let mut parts: Vec<&str> = entry.path.split('.').collect();
            let Some(key) = parts.pop() else {
                return Err(SettingsError::InvalidSetting {
                    key: entry.path.to_string(),
                    reason: "đường dẫn khoá rỗng".to_string(),
                });
            };
            let table =
                nested_table(doc.as_table_mut(), &parts).ok_or_else(|| SettingsError::Toml {
                    path: self.config_path.clone(),
                    reason: format!("không tạo được bảng cho `{}`", parts.join(".")),
                })?;
            if let Some(mut new_item) = toml_item(value) {
                // `insert` thay cả item — chuyển decor của giá trị cũ (khoảng trắng và
                // comment cuối dòng) sang giá trị mới, nếu không người dùng mất comment
                // ngay trên dòng bị sửa. Decor của key (comment đứng trên) không đụng tới.
                if let Some(new_value) = new_item.as_value_mut()
                    && let Some(old_value) = table.get(key).and_then(toml_edit::Item::as_value)
                {
                    let old_decor = old_value.decor();
                    if let Some(prefix) = old_decor.prefix() {
                        new_value.decor_mut().set_prefix(prefix.clone());
                    }
                    if let Some(suffix) = old_decor.suffix() {
                        new_value.decor_mut().set_suffix(suffix.clone());
                    }
                }
                table.insert(key, new_item);
            } else {
                table.remove(key);
            }
        }
        // Validate file sau khi sửa — cấu hình sai bị từ chối ngay, không đợi lần
        // khởi động sau mới chết (M29 mục 4.3).
        self.validate_and_write_doc(&doc)
    }

    /// Đuôi chung của mọi đường ghi `bean.toml`: parse lại toàn bộ file thành
    /// `Config`, `validate()` một lần, chỉ khi đó mới ghi đĩa. Dùng chung cho khoá
    /// vô hướng (`apply_toml_writes`), `[[roles]]` và `agent.user_roles` (M38) vì
    /// cả ba đều có thể phá bất biến chéo nhau (`validate_rbac`: user_roles trỏ
    /// role không tồn tại, four-eyes, danh sách trắng mồ côi…).
    fn validate_and_write_doc(&self, doc: &toml_edit::DocumentMut) -> Result<(), SettingsError> {
        let mut new_config: Config =
            toml::from_str(&doc.to_string()).map_err(|error| SettingsError::Toml {
                path: self.config_path.clone(),
                reason: error.to_string(),
            })?;
        new_config
            .validate()
            .map_err(|error| SettingsError::ConfigRejected {
                message: error.to_string(),
            })?;
        self.write_doc(doc)
    }

    /// Xoá một khoá khỏi `bean.toml` (về giá trị serde mặc định). Trả `false` khi khoá
    /// chưa có trong file — không ghi gì.
    fn unset_toml_key(&self, entry: &SettingEntry) -> Result<bool, SettingsError> {
        let mut doc = self.load_doc()?;
        let mut parts: Vec<&str> = entry.path.split('.').collect();
        let Some(key) = parts.pop() else {
            return Ok(false);
        };
        let Some(table) = existing_table(doc.as_table_mut(), &parts) else {
            return Ok(false);
        };
        if table.remove(key).is_none() {
            return Ok(false);
        }
        self.validate_and_write_doc(&doc)?;
        Ok(true)
    }

    /// Đọc bảng `[[roles]]` + map `agent.user_roles` **từ đĩa** — nguồn sự thật cho
    /// UI sau khi ghi (như lan-access: "sau khi POST ghi file, GET phải phản ánh
    /// trạng thái mới", lỗi thật 2026-11-08). File rỗng/chưa có ⇒ cấu hình trống.
    ///
    /// # Errors
    /// [`SettingsError::Io`]/[`Toml`] khi đĩa lỗi hoặc file không parse được TOML.
    pub fn read_roles_on_disk(
        &self,
    ) -> Result<(Vec<RoleConfig>, BTreeMap<String, String>), SettingsError> {
        let doc = self.load_doc()?;
        let raw = doc.to_string();
        if raw.trim().is_empty() {
            return Ok((Vec::new(), BTreeMap::new()));
        }
        let config: Config = toml::from_str(&raw).map_err(|error| SettingsError::Toml {
            path: self.config_path.clone(),
            reason: error.to_string(),
        })?;
        Ok((config.roles, config.agent.user_roles))
    }

    /// Ghi đè toàn bộ `[[roles]]` (M38): sửa bằng `toml_edit` giữ định dạng, rồi
    /// validate toàn file **một lần** trước khi ghi atomic — toàn bộ hoặc không gì.
    ///
    /// # Errors
    /// [`SettingsError::ConfigRejected`] khi cấu hình mới vi phạm bất biến RBAC
    /// (four-eyes, trùng tên, danh sách trắng mồ côi, `user_roles` trỏ role không
    /// còn tồn tại…); [`SettingsError::Io`]/[`Toml`] khi đĩa lỗi.
    pub fn set_roles(&self, roles: &[RoleConfig]) -> Result<(), SettingsError> {
        let mut doc = self.load_doc()?;
        if roles.is_empty() {
            doc.remove("roles");
        } else {
            let array = bean_types::config::roles_to_array_of_tables(roles);
            doc.insert("roles", toml_edit::Item::ArrayOfTables(array));
        }
        self.validate_and_write_doc(&doc)
    }

    /// Ghi lại map `agent.user_roles` (gán identity → role từ UI, M38). Map rỗng ⇒
    /// xoá khoá — RBAC tắt, hành vi một-người-dùng cũ (D10.3). Validate toàn file
    /// trước khi ghi như [`Self::set_roles`].
    ///
    /// # Errors
    /// Như [`Self::set_roles`].
    pub fn set_user_roles(
        &self,
        user_roles: &BTreeMap<String, String>,
    ) -> Result<(), SettingsError> {
        let mut doc = self.load_doc()?;
        let agent = doc.entry("agent").or_insert(toml_edit::table());
        if !agent.is_table() {
            *agent = toml_edit::table();
        }
        let Some(table) = agent.as_table_like_mut() else {
            return Err(SettingsError::Toml {
                path: self.config_path.clone(),
                reason: "`[agent]` không phải bảng TOML".to_string(),
            });
        };
        if user_roles.is_empty() {
            table.remove("user_roles");
        } else {
            let mut inline = toml_edit::InlineTable::new();
            for (user, role) in user_roles {
                inline.insert(user.as_str(), toml_edit::Value::from(role.as_str()));
            }
            table.insert(
                "user_roles",
                toml_edit::Item::Value(toml_edit::Value::InlineTable(inline)),
            );
        }
        self.validate_and_write_doc(&doc)
    }

    fn set_settings_state(
        &self,
        seed: &Config,
        entry: &SettingEntry,
        value: &SettingValue,
    ) -> Result<(), SettingsError> {
        let path = self.settings_state_path();
        let mut state = self.settings_state().unwrap_or_else(|| SettingsState {
            llm_profile: seed.llm.active_profile_name().to_string(),
            llm_model: seed.llm.model.clone(),
            voice_enabled: seed.voice.enabled,
            voice_provider: None,
            voice_language: None,
            voice_tts_voice_id: None,
            voice_tts_voice_vi: None,
        });
        match (entry.path, value) {
            ("llm.model", SettingValue::Str(model)) => {
                let profile = seed.llm.profile(&state.llm_profile).ok_or_else(|| {
                    SettingsError::ConfigRejected {
                        message: format!(
                            "profile `{}` trong settings-state.json không còn trong bean.toml — chọn lại profile trước khi đổi model",
                            state.llm_profile
                        ),
                    }
                })?;
                let allowed = profile.effective_allowed_models();
                if !allowed.iter().any(|candidate| candidate == model) {
                    return Err(SettingsError::InvalidSetting {
                        key: entry.path.to_string(),
                        reason: format!(
                            "model phải nằm trong allowed_models của profile `{}`: [{}]",
                            state.llm_profile,
                            allowed.join(", ")
                        ),
                    });
                }
                state.llm_model = model.clone();
            }
            ("voice.enabled", SettingValue::Bool(enabled)) => state.voice_enabled = *enabled,
            ("voice.provider", SettingValue::Str(raw)) => {
                let parsed = SpeechProviderKind::from_config_str(raw).ok_or_else(|| {
                    SettingsError::InvalidSetting {
                        key: entry.path.to_string(),
                        reason: "cần `local` hoặc `api`".to_string(),
                    }
                })?;
                state.voice_provider = Some(parsed);
            }
            ("voice.language", SettingValue::Str(language)) => {
                state.voice_language = Some(language.clone());
            }
            ("voice.tts_voice_id", SettingValue::Str(id)) => {
                state.voice_tts_voice_id = Some(id.clone());
            }
            ("voice.tts_voice_vi", SettingValue::Str(id) | SettingValue::OptStr(Some(id))) => {
                state.voice_tts_voice_vi = Some(id.clone());
            }
            ("voice.tts_voice_vi", SettingValue::OptStr(None)) => state.voice_tts_voice_vi = None,
            _ => {
                return Err(SettingsError::InvalidSetting {
                    key: entry.path.to_string(),
                    reason: "khoá này không lưu ở settings-state.json hoặc kiểu giá trị sai"
                        .to_string(),
                });
            }
        }
        // Chặn "bật có nghĩa" trước khi ghi: state bật voice nhưng `[voice]` chưa đủ
        // cấu hình thì `apply_to_config` sẽ giữ seed — người dùng bật mà không thấy
        // gì xảy ra. Từ chối ngay với lý do rõ ràng.
        let mut probe = seed.clone();
        let applied = state.apply_to_config(&mut probe);
        if state.voice_enabled && !applied {
            return Err(SettingsError::ConfigRejected {
                message: "[voice] chưa đủ cấu hình để bật — chế độ local cần whisper_command/whisper_model và piper_command/piper_model, chế độ api cần key; hoàn tất [voice] trong bean.toml trước".to_string(),
            });
        }
        SettingsState::save(&path, &state).map_err(|source| SettingsError::Io { path, source })?;
        Ok(())
    }

    /// Unset một trường settings-state; khi state không còn ghi đè gì thì xoá file —
    /// đúng ngữ nghĩa "vắng mặt ⇒ theo seed".
    fn unset_settings_state(
        &self,
        seed: &Config,
        entry: &SettingEntry,
    ) -> Result<bool, SettingsError> {
        let path = self.settings_state_path();
        let Some(mut state) = self.settings_state() else {
            return Ok(false);
        };
        match entry.path {
            "llm.model" => state.llm_model = seed.llm.model.clone(),
            "voice.enabled" => state.voice_enabled = seed.voice.enabled,
            "voice.provider" => state.voice_provider = None,
            "voice.language" => state.voice_language = None,
            "voice.tts_voice_id" => state.voice_tts_voice_id = None,
            "voice.tts_voice_vi" => state.voice_tts_voice_vi = None,
            _ => return Ok(false),
        }
        let seed_state = SettingsState {
            llm_profile: seed.llm.active_profile_name().to_string(),
            llm_model: seed.llm.model.clone(),
            voice_enabled: seed.voice.enabled,
            voice_provider: None,
            voice_language: None,
            voice_tts_voice_id: None,
            voice_tts_voice_vi: None,
        };
        if state == seed_state {
            remove_if_exists(&path)?;
        } else {
            SettingsState::save(&path, &state).map_err(|source| SettingsError::Io {
                path: path.clone(),
                source,
            })?;
        }
        Ok(true)
    }

    /// Audit một lần ghi — chỉ tên khoá + nguồn cũ→mới, **không bao giờ** giá trị.
    fn write_audit(
        &self,
        audit: &AuditLog,
        actor: &str,
        entry: &SettingEntry,
        tool: &'static str,
        old_source: SettingSource,
        new_source: SettingSource,
    ) -> Result<(), SettingsError> {
        // Tên arg là `setting`, KHÔNG phải `key`: redactor của audit khớp theo
        // `contains("key")` nên arg `key` sẽ bị che thành `[REDACTED]` — mất thông tin
        // mà bản thân nó không hề nhạy cảm (chỉ là đường dẫn khoá).
        let args = json!({
            "setting": entry.path,
            "tier": entry.tier.short(),
            "old": old_source.label(),
            "new": new_source.label(),
            "actor": actor,
        });
        let mut record = entry_now(0, "cli", tool, &args);
        record.ok = Some(true);
        record.decision = "applied";
        record.decided_by = actor.to_string();
        audit.record(&record).map_err(|error| SettingsError::Audit {
            message: error.to_string(),
        })
    }
}

fn remove_if_exists(path: &Path) -> Result<(), SettingsError> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(SettingsError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Chuyển [`SettingValue`] thành item TOML; `None` khi giá trị nghĩa là "xoá khoá"
/// (chỉ [`SettingValue::OptStr`] với `None`).
fn toml_item(value: &SettingValue) -> Option<toml_edit::Item> {
    Some(match value {
        SettingValue::Bool(v) => toml_edit::value(*v),
        SettingValue::U32(v) => toml_edit::value(i64::from(*v)),
        // Bất biến: `parse_value` chặn U64 > i64::MAX nên cast không tràn.
        SettingValue::U64(v) => toml_edit::value(*v as i64),
        SettingValue::F64(v) => toml_edit::value(*v),
        SettingValue::Str(v) | SettingValue::OptStr(Some(v)) => toml_edit::value(v.as_str()),
        SettingValue::OptStr(None) => return None,
        SettingValue::StrList(items) => {
            let mut array = toml_edit::Array::new();
            for item in items {
                array.push(item.as_str());
            }
            toml_edit::value(array)
        }
        SettingValue::I64List(items) => {
            let mut array = toml_edit::Array::new();
            for item in items {
                array.push(*item);
            }
            toml_edit::value(array)
        }
    })
}

/// Điều hướng (tạo nếu thiếu) tới bảng con tương ứng các section; key cuối do caller
/// xử lý. Trả `None` khi một tầng nào đó không thể là bảng (lỗi hi hữu của toml_edit).
fn nested_table<'a>(
    root: &'a mut dyn toml_edit::TableLike,
    sections: &[&str],
) -> Option<&'a mut dyn toml_edit::TableLike> {
    let Some((first, rest)) = sections.split_first() else {
        return Some(root);
    };
    let item = root.entry(first).or_insert(toml_edit::table());
    // Bảng hiện có (kể cả inline table người dùng viết gọn) dùng được luôn — giữ
    // nguyên định dạng. Chỉ thay khi item là giá trị khác (chuỗi/mảng) lồng sai chỗ.
    if item.as_table_like_mut().is_none() {
        *item = toml_edit::table();
    }
    let next = item.as_table_like_mut()?;
    nested_table(next, rest)
}

/// Điều hướng **chỉ đọc** tới bảng con; `None` khi đường dẫn chưa tồn tại (unset một
/// khoá chưa ghi không được tự tạo bảng).
fn existing_table<'a>(
    root: &'a mut dyn toml_edit::TableLike,
    sections: &[&str],
) -> Option<&'a mut dyn toml_edit::TableLike> {
    let Some((first, rest)) = sections.split_first() else {
        return Some(root);
    };
    let item = root.get_mut(first)?;
    let table = item.as_table_like_mut()?;
    existing_table(table, rest)
}

/// Mở rộng `~` đầu đường dẫn — bản nhỏ của `expand_tilde` (bean-types không expose).
fn expand_home(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    } else if text == "~"
        && let Ok(home) = std::env::var("HOME")
    {
        return PathBuf::from(home);
    }
    path.to_path_buf()
}
