#![allow(clippy::unwrap_used, clippy::expect_used)]
use crate::SettingsError;
use bean_security::AuditLog;
use bean_types::config::SETTINGS_STATE_FILE;
use std::path::{Path, PathBuf};

use super::*;
use bean_types::config::{Config, SettingsState};

/// Ghi nội dung `bean.toml` vào thư mục tạm, tự nối `[data] dir` trỏ vào tempdir
/// để state/audit không bao giờ rơi vào `$HOME` thật. Nội dung test không được
/// chứa `[data]`.
fn write_config(dir: &tempfile::TempDir, content: &str) -> PathBuf {
    let path = dir.path().join("bean.toml");
    let full = format!("{content}\n[data]\ndir = \"{}\"\n", dir.path().display());
    std::fs::write(&path, full).unwrap();
    path
}

fn service(config_path: &Path) -> SettingsService {
    let seed = Config::load(config_path).unwrap();
    // `data.dir` trong file trỏ vào tempdir — service tự đọc đúng chỗ đó.
    SettingsService::new(&seed, Some(config_path))
}

#[test]
fn seed_get_matches_boot_config_for_tilde_paths() {
    // `data.dir = "~/…"` trên đĩa: `get()` phải trả giá trị đã chuẩn hoá y như
    // config lúc boot (Config::load expand `~`) — nếu không, phép so "đĩa vs
    // đang chạy" của khoá `apply = restart` lệch vĩnh viễn và banner restart
    // không bao giờ tắt dù restart đã chạy xong (lỗi thật 2026-11-24).
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bean.toml");
    std::fs::write(&path, "[data]\ndir = \"~/bean-seed-expand\"\n").unwrap();
    let service = SettingsService::new(&Config::load(&path).unwrap(), Some(&path));
    let boot = Config::load(&path).unwrap();
    let value = service.get(lookup("data.dir").unwrap()).value;
    assert_eq!(value, boot.data.dir.display().to_string());
    assert!(!value.starts_with('~'), "seed phải expand `~` như lúc boot");
}

#[test]
fn unknown_key_is_not_in_schema() {
    assert!(lookup("khong.co.tren.troi").is_none());
    assert!(lookup("PATH").is_none());
    assert!(lookup("user_roles").is_none());
    assert!(lookup("llm.model").is_some());
    assert!(lookup("security.sandbox.cpus").is_some());
}

#[test]
fn parse_value_kinds() {
    let entry = lookup("telegram.enabled").unwrap();
    assert_eq!(
        parse_value(entry, "true").unwrap(),
        SettingValue::Bool(true)
    );
    assert_eq!(
        parse_value(entry, " FALSE ").unwrap(),
        SettingValue::Bool(false)
    );
    assert!(parse_value(entry, "co").is_err());

    let entry = lookup("agent.max_steps").unwrap();
    assert_eq!(parse_value(entry, "42").unwrap(), SettingValue::U32(42));
    assert!(parse_value(entry, "x42").is_err());

    let entry = lookup("security.daily_token_budget").unwrap();
    assert_eq!(
        parse_value(entry, "5000000").unwrap(),
        SettingValue::U64(5_000_000)
    );
    assert!(
        parse_value(entry, "18446744073709551615").is_err(),
        "vượt i64::MAX bị chặn"
    );

    let entry = lookup("telegram.allowed_user_ids").unwrap();
    assert_eq!(
        parse_value(entry, "[1,2]").unwrap(),
        SettingValue::I64List(vec![1, 2])
    );
    assert_eq!(
        parse_value(entry, "1, 2").unwrap(),
        SettingValue::I64List(vec![1, 2])
    );
    assert!(parse_value(entry, "1, hai").is_err());

    let entry = lookup("tools.enabled").unwrap();
    assert_eq!(
        parse_value(entry, r#"["files", "web"]"#).unwrap(),
        SettingValue::StrList(vec!["files".into(), "web".into()])
    );
    assert_eq!(
        parse_value(entry, "files, web").unwrap(),
        SettingValue::StrList(vec!["files".into(), "web".into()])
    );

    let entry = lookup("llm.base_url").unwrap();
    assert_eq!(parse_value(entry, "").unwrap(), SettingValue::OptStr(None));
    assert_eq!(
        parse_value(entry, " http://localhost:11434/v1 ").unwrap(),
        SettingValue::OptStr(Some("http://localhost:11434/v1".into()))
    );

    let entry = lookup("security.sandbox.cpus").unwrap();
    assert_eq!(parse_value(entry, "2.5").unwrap(), SettingValue::F64(2.5));
}

#[test]
fn set_writes_toml_and_keeps_comments() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_config(
        &dir,
        "# cấu hình của tôi\n[agent]\nmax_steps = 10 # giữ cmt\n",
    );
    let store = service(&path);
    let audit = AuditLog::open(dir.path()).unwrap();

    let entry = lookup("agent.timezone").unwrap();
    let value = parse_value(entry, "Europe/Paris").unwrap();
    let outcome = store.set(entry, value, &audit, "test:actor").unwrap();
    assert_eq!(outcome.apply, SettingApply::Hot);
    assert_eq!(outcome.new_source, SettingSource::BeanToml);

    // Sửa tiếp chính khoá có comment cuối dòng — comment phải còn nguyên.
    let entry = lookup("agent.max_steps").unwrap();
    let value = parse_value(entry, "60").unwrap();
    store.set(entry, value, &audit, "test:actor").unwrap();

    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(
        raw.contains("# cấu hình của tôi"),
        "comment đầu file phải giữ nguyên"
    );
    assert!(
        raw.contains("# giữ cmt"),
        "comment cuối dòng phải giữ nguyên"
    );
    assert!(
        raw.contains("max_steps = 60 # giữ cmt"),
        "comment phải sống sót qua việc sửa chính khoá đó"
    );
    assert!(raw.contains("timezone = \"Europe/Paris\""));

    let reloaded = Config::load(&path).unwrap();
    assert_eq!(reloaded.agent.timezone, "Europe/Paris");
    assert_eq!(reloaded.agent.max_steps, 60);
}

#[test]
fn set_rejects_value_that_fails_validate_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_config(&dir, "[tools]\nenabled = [\"files\"]\n");
    let before = std::fs::read_to_string(&path).unwrap();
    let store = service(&path);
    let audit = AuditLog::open(dir.path()).unwrap();

    let entry = lookup("tools.enabled").unwrap();
    let value = parse_value(entry, "files, khong-ton-tai").unwrap();
    let result = store.set(entry, value, &audit, "test:actor");
    assert!(result.is_err(), "validate phải từ chối nhóm tool lạ");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        before,
        "file không được ghi"
    );
}

#[test]
fn set_rejects_unparsable_toml_value() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_config(&dir, "");
    let before = std::fs::read_to_string(&path).unwrap();
    let store = service(&path);
    let audit = AuditLog::open(dir.path()).unwrap();

    let entry = lookup("web.bind").unwrap();
    let value = parse_value(entry, "khong-phai-socket-addr").unwrap();
    assert!(store.set(entry, value, &audit, "test:actor").is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn set_many_enables_lan_in_one_validate_where_single_sets_are_rejected() {
    // Từng khoá riêng lẻ đều rơi vào trạng thái nửa chừng bị validate từ chối:
    // bind ngoài loopback + allow_remote=false là lỗi thật (allow_remote=true khi
    // bind còn loopback chỉ là warning), nên một lượt set lẻ không đủ — chỉ
    // set_many (atomic) chuyển đổi gọn gàng cả hai chiều.
    let dir = tempfile::tempdir().unwrap();
    let path = write_config(&dir, "[agent]\nworkspace = \"./workspace\"\n");
    let initial = std::fs::read_to_string(&path).unwrap();
    let store = service(&path);
    let audit = AuditLog::open(dir.path()).unwrap();
    let bind = lookup("web.bind").unwrap();
    let allow_remote = lookup("web.allow_remote").unwrap();
    let public_origin = lookup("web.public_origin").unwrap();

    let bind_lan = parse_value(bind, "0.0.0.0:7878").unwrap();
    assert!(
        store
            .set(bind, bind_lan.clone(), &audit, "test:actor")
            .is_err(),
        "bind ngoài loopback khi allow_remote=false phải bị từ chối"
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        initial,
        "set bị từ chối không được đụng file"
    );

    let remote_on = parse_value(allow_remote, "true").unwrap();
    store
        .set_many(
            &[
                (allow_remote, remote_on),
                (bind, bind_lan),
                (
                    public_origin,
                    parse_value(public_origin, "http://192.168.1.29:7878").unwrap(),
                ),
            ],
            &audit,
            "test:actor",
        )
        .unwrap();
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(
        written.contains("0.0.0.0:7878"),
        "thiếu bind LAN: {written}"
    );
    assert!(
        written.contains("allow_remote = true"),
        "thiếu allow_remote: {written}"
    );
    assert!(
        written.contains("http://192.168.1.29:7878"),
        "thiếu public_origin: {written}"
    );

    // Đường về lại loopback cũng phải atomic: bind về loopback khi
    // allow_remote còn true là trạng thái nửa chừng bị từ chối.
    store
        .set_many(
            &[
                (
                    public_origin,
                    parse_value(public_origin, "http://127.0.0.1:7878").unwrap(),
                ),
                (bind, parse_value(bind, "127.0.0.1:7878").unwrap()),
                (allow_remote, parse_value(allow_remote, "false").unwrap()),
            ],
            &audit,
            "test:actor",
        )
        .unwrap();
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(
        written.contains("127.0.0.1:7878"),
        "phải về loopback: {written}"
    );
    assert!(
        written.contains("allow_remote = false"),
        "phải tắt remote: {written}"
    );

    // Audit: một event `config.set` cho mỗi khoá đã ghi, không chứa giá trị.
    let entries = audit.read_recent(None, 100);
    let config_sets = entries
        .iter()
        .filter(|entry| entry.get("tool").and_then(serde_json::Value::as_str) == Some("config.set"))
        .count();
    assert_eq!(
        config_sets, 6,
        "mỗi khoá mỗi lần set_many một event: {entries:?}"
    );
    let raw = serde_json::to_string(&entries).unwrap();
    assert!(
        !raw.contains("192.168"),
        "audit không được chứa giá trị: {raw}"
    );
}

#[test]
fn set_many_rejects_state_keys_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_config(&dir, "[agent]\nworkspace = \"./workspace\"\n");
    let before = std::fs::read_to_string(&path).unwrap();
    let store = service(&path);
    let audit = AuditLog::open(dir.path()).unwrap();

    // llm.model là khoá SettingsState — set_many từ chối, file nguyên vẹn.
    let model = lookup("llm.model").unwrap();
    let bind = lookup("web.bind").unwrap();
    let result = store.set_many(
        &[
            (bind, parse_value(bind, "127.0.0.1:7878").unwrap()),
            (model, parse_value(model, "m2").unwrap()),
        ],
        &audit,
        "test:actor",
    );
    assert!(result.is_err(), "khoá state không được phép vào set_many");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    assert!(
        audit.read_recent(None, 100).is_empty(),
        "không được ghi audit"
    );
}

#[test]
fn set_llm_model_writes_state_and_rejects_outside_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_config(
        &dir,
        "[llm]\nmodel = \"m1\"\nallowed_models = [\"m1\", \"m2\"]\n",
    );
    let store = service(&path);
    let audit = AuditLog::open(dir.path()).unwrap();

    let entry = lookup("llm.model").unwrap();
    let value = parse_value(entry, "m2").unwrap();
    let outcome = store.set(entry, value, &audit, "test:actor").unwrap();
    assert_eq!(outcome.new_source, SettingSource::SettingsState);
    assert_eq!(
        SettingsState::load(&dir.path().join(SETTINGS_STATE_FILE)),
        Some(SettingsState {
            llm_profile: "default".into(),
            llm_model: "m2".into(),
            voice_enabled: false,
            voice_provider: None,
            voice_language: None,
            voice_tts_voice_id: None,
            voice_tts_voice_vi: None,
        })
    );
    assert!(
        !std::fs::read_to_string(&path)
            .unwrap()
            .contains("model = \"m2\""),
        "llm.model là lựa chọn runtime — không được ghi vào bean.toml"
    );

    let value = parse_value(entry, "m3").unwrap();
    assert!(store.set(entry, value, &audit, "test:actor").is_err());
    assert_eq!(
        SettingsState::load(&dir.path().join(SETTINGS_STATE_FILE)),
        Some(SettingsState {
            llm_profile: "default".into(),
            llm_model: "m2".into(),
            voice_enabled: false,
            voice_provider: None,
            voice_language: None,
            voice_tts_voice_id: None,
            voice_tts_voice_vi: None,
        })
    );
}

#[test]
fn unset_restores_default_and_removes_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_config(&dir, "[agent]\nmax_steps = 10\n");
    let store = service(&path);
    let audit = AuditLog::open(dir.path()).unwrap();

    let entry = lookup("agent.max_steps").unwrap();
    let value = parse_value(entry, "50").unwrap();
    store.set(entry, value, &audit, "test:actor").unwrap();
    let read = store.get(entry);
    assert_eq!(read.value, "50");
    assert_eq!(read.source, SettingSource::BeanToml);

    store.unset(entry, &audit, "test:actor").unwrap();
    assert!(
        !std::fs::read_to_string(&path)
            .unwrap()
            .contains("max_steps")
    );
    let read = store.get(entry);
    assert_eq!(read.value, "25");
    assert_eq!(read.source, SettingSource::Default);
}

#[test]
fn unset_untouched_key_is_noop() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_config(&dir, "[agent]\nmax_steps = 10\n");
    let before = std::fs::read_to_string(&path).unwrap();
    let store = service(&path);
    let audit = AuditLog::open(dir.path()).unwrap();

    // `agent.timezone` không có trong file — unset không ghi gì.
    let entry = lookup("agent.timezone").unwrap();
    let outcome = store.unset(entry, &audit, "test:actor").unwrap();
    assert_eq!(outcome.old_source, SettingSource::Default);
    assert_eq!(outcome.new_source, SettingSource::Default);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn voice_state_set_get_unset_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_config(
        &dir,
        // Seed `[voice]` đủ cấu hình local — thiếu model thì `voice_configured()`
        // = false và bật state bị từ chối, không test được roundtrip.
        "[voice]\nenabled = false\nwhisper_model = \"/models/ggml-base.bin\"\npiper_model = \"/models/vi_VN-huynh-medium.onnx\"\n",
    );
    let store = service(&path);
    let audit = AuditLog::open(dir.path()).unwrap();

    let enabled = lookup("voice.enabled").unwrap();
    let vi = lookup("voice.tts_voice_vi").unwrap();

    let read = store.get(enabled);
    assert_eq!(read.value, "false");
    assert_eq!(read.source, SettingSource::BeanToml);

    let value = parse_value(enabled, "true").unwrap();
    store.set(enabled, value, &audit, "test:actor").unwrap();
    let read = store.get(enabled);
    assert_eq!(read.value, "true");
    assert_eq!(read.source, SettingSource::SettingsState);

    let value = parse_value(vi, "giọng-việt").unwrap();
    store.set(vi, value, &audit, "test:actor").unwrap();
    let read = store.get(vi);
    assert_eq!(read.value, "giọng-việt");
    assert_eq!(read.source, SettingSource::SettingsState);

    // Unset từng trường; state còn tts_voice_vi chưa xoá nên file vẫn còn.
    store.unset(enabled, &audit, "test:actor").unwrap();
    assert!(dir.path().join(SETTINGS_STATE_FILE).exists());
    store.unset(vi, &audit, "test:actor").unwrap();
    assert!(
        !dir.path().join(SETTINGS_STATE_FILE).exists(),
        "state về đúng seed — file phải bị xoá"
    );
    let read = store.get(enabled);
    assert_eq!(read.value, "false");
    assert_eq!(read.source, SettingSource::BeanToml);
}

#[test]
fn enabling_voice_without_complete_section_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    // Seed thiếu whisper_model/piper_model — `voice_configured()` = false.
    let path = write_config(&dir, "[voice]\nenabled = false\n");
    let store = service(&path);
    let audit = AuditLog::open(dir.path()).unwrap();

    let enabled = lookup("voice.enabled").unwrap();
    let value = parse_value(enabled, "true").unwrap();
    let error = store
        .set(enabled, value, &audit, "test:actor")
        .expect_err("bật voice thiếu cấu hình phải bị từ chối");
    assert!(matches!(error, SettingsError::ConfigRejected { .. }));
    assert!(
        !dir.path().join(SETTINGS_STATE_FILE).exists(),
        "không được ghi state khi bị từ chối"
    );
}

#[test]
fn unset_llm_model_removes_state_when_matching_seed() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_config(
        &dir,
        "[llm]\nmodel = \"m1\"\nallowed_models = [\"m1\", \"m2\"]\n",
    );
    let store = service(&path);
    let audit = AuditLog::open(dir.path()).unwrap();

    let entry = lookup("llm.model").unwrap();
    let value = parse_value(entry, "m2").unwrap();
    store.set(entry, value, &audit, "test:actor").unwrap();
    assert!(dir.path().join(SETTINGS_STATE_FILE).exists());

    store.unset(entry, &audit, "test:actor").unwrap();
    assert!(
        !dir.path().join(SETTINGS_STATE_FILE).exists(),
        "state trùng seed — file phải bị xoá"
    );
    let read = store.get(entry);
    assert_eq!(read.value, "m1");
    assert_eq!(read.source, SettingSource::BeanToml);
}

#[test]
fn audit_contains_no_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_config(&dir, "");
    let store = service(&path);
    let audit = AuditLog::open(dir.path()).unwrap();

    let entry = lookup("agent.timezone").unwrap();
    let value = parse_value(entry, "Europe/Paris").unwrap();
    store.set(entry, value, &audit, "test:actor").unwrap();

    let content = std::fs::read_to_string(dir.path().join("audit.jsonl")).unwrap();
    assert!(
        content.contains("\"setting\":\"agent.timezone\""),
        "{content}"
    );
    assert!(content.contains("config.set"), "{content}");
    assert!(
        !content.contains("Europe/Paris"),
        "audit không được chứa giá trị: {content}"
    );
}

#[test]
fn every_schema_entry_has_a_value_branch() {
    for entry in SETTINGS {
        let value = value_from_config(&Config::default(), entry);
        assert!(
            !value.starts_with("<không có nhánh"),
            "{} thiếu nhánh trong value_from_config",
            entry.path
        );
    }
}

#[test]
fn every_entry_is_reachable_via_lookup_and_paths_are_unique() {
    // Bảng giữ thứ tự nhóm theo section cho dễ bảo trì; thứ tự hiển thị do CLI
    // sort khi in. Bất biến cần giữ là: path duy nhất + lookup tìm được mọi dòng.
    let mut paths: Vec<&str> = SETTINGS.iter().map(|entry| entry.path).collect();
    let total = paths.len();
    paths.sort_unstable();
    paths.dedup();
    assert_eq!(paths.len(), total, "path trong bảng phải duy nhất");
    for path in paths {
        assert!(lookup(path).is_some(), "lookup phải tìm được {path}");
    }
}

#[test]
fn schema_covers_tier_b_security_keys() {
    // D19.4: các khoá bảo mật bắt buộc phải là tầng B.
    let must_be_b = [
        "security.sandbox.mode",
        "web.bind",
        "web.public_origin",
        "agent.workspace",
        "data.dir",
        "browser.allowed_origins",
    ];
    for path in must_be_b {
        let entry = lookup(path).expect("khoá bảo mật phải có trong bảng");
        assert_eq!(entry.tier, SettingTier::B, "{path} phải là tầng B");
    }
}
