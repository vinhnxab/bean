//! Test cho `config.rs`: parse, kiểm tra ngữ nghĩa, và sự khớp giữa `bean.example.toml`
//! với các struct (agents.md mục 20: "config (thiếu env, sai kiểu)").
//!
//! File test được phép `unwrap`/`panic` (workspace lint chỉ áp cho code sản phẩm).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};

use bean_types::config::{
    Config, ConfigError, DEFAULT_PROFILE_NAME, LlmProviderKind, LlmState, QaConfig, QaRunner,
    QaSandboxConfig, QaSuiteConfig, SandboxMode, WebSearchProvider, apply_persisted_llm_state,
    state_path,
};

/// Ghi nội dung TOML ra file tạm và trả về (thư mục tạm, đường dẫn file).
fn write_config(body: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bean.toml");
    std::fs::write(&path, body).unwrap();
    (dir, path)
}

/// Đường dẫn tới `bean.example.toml` ở gốc repo.
fn example_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bean.example.toml")
}

#[test]
fn example_file_parses_and_validates() {
    // Test này bắt lỗi "file mẫu lệch với struct" — cực dễ xảy ra khi thêm trường cấu hình.
    let config = Config::load(&example_path()).expect("bean.example.toml phải nạp được");
    assert_eq!(config.agent.max_steps, 25);
    assert_eq!(
        config.agent.allowed_users,
        vec![
            "web:admin".to_string(),
            "cli:local".to_string(),
            "telegram:123456789".to_string(),
        ]
    );
    assert_eq!(config.llm.provider.as_str(), "anthropic");
    assert_eq!(config.llm.model, "claude-sonnet-5");
    assert_eq!(config.security.sandbox.mode, SandboxMode::Docker);
    assert_eq!(config.security.sandbox.memory, "512m");
    assert!(!config.security.sandbox.network);
    assert_eq!(config.security.confirm_timeout_seconds, 300);
    assert!(config.learning.enabled);
    assert_eq!(config.learning.min_tool_calls, 5);
    assert_eq!(config.learning.proposal_interval_minutes, 60);
    assert_eq!(config.tools.web_search.provider, WebSearchProvider::Tavily);
    assert_eq!(config.mcp_servers.len(), 1);
    assert_eq!(config.mcp_servers[0].name, "example");
    assert!(!config.mcp_servers[0].trust);
}

#[test]
fn missing_file_is_read_error() {
    let err = Config::load(Path::new("/nonexistent/bean.toml")).unwrap_err();
    assert!(
        matches!(err, ConfigError::Read { .. }),
        "phải là Read, nhận {err:?}"
    );
}

#[test]
fn wrong_type_is_parse_error() {
    let (_dir, path) = write_config("[agent]\nmax_steps = \"hai mươi lăm\"\n");
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(err, ConfigError::Parse { .. }),
        "phải là Parse, nhận {err:?}"
    );
}

#[test]
fn unknown_key_is_rejected() {
    let (_dir, path) = write_config("[agent]\nmax_step = 10\n"); // thiếu `s` — lỗi gõ thường gặp
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(err, ConfigError::Parse { .. }),
        "phải là Parse (deny_unknown_fields), nhận {err:?}"
    );
}

#[test]
fn invalid_semantic_values_are_rejected() {
    let cases = [
        ("[agent]\nmax_steps = 0\n", "max_steps"),
        (
            "[agent]\ncontext_budget_tokens = 10\n",
            "context_budget_tokens",
        ),
        ("[agent]\ntimezone = \"\"\n", "timezone"),
        ("[agent]\nallowed_users = []\n", "allowed_users"),
        (
            "[tools]\nenabled = [\"files\", \"telepathy\"]\n",
            "tools.enabled",
        ),
        (
            "[tools.web_search]\nprovider = \"searxng\"\n",
            "tools.web_search.base_url",
        ),
        (
            "[tools.web_search]\nbase_url = \"file:///tmp/search\"\n",
            "tools.web_search.base_url",
        ),
        ("[llm]\nmodel = \"\"\n", "llm.model"),
        ("[llm]\nmax_tokens = 0\n", "llm.max_tokens"),
        ("[llm]\nsmall_model = \"\"\n", "llm.small_model"),
        (
            "[llm]\nreasoning_effort = \"extreme\"\n",
            "llm.reasoning_effort",
        ),
        (
            "[llm]\nfallback_profiles = [\"khong-ton-tai\"]\n",
            "llm.fallback_profiles",
        ),
        (
            "[llm]\nfallback_profiles = [\"\"]\n",
            "llm.fallback_profiles",
        ),
        (
            "[llm]\nfallback_profiles = [\"default\", \"default\"]\n",
            "llm.fallback_profiles",
        ),
        ("[learning]\nmin_tool_calls = 0\n", "min_tool_calls"),
        (
            "[learning]\nproposal_interval_minutes = 0\n",
            "proposal_interval_minutes",
        ),
        ("[llm]\nallowed_models = [\"khac\"]\n", "allowed_models"),
        ("[security]\ndaily_token_budget = 0\n", "daily_token_budget"),
        (
            "[security]\nconfirm_timeout_seconds = 5\n",
            "confirm_timeout_seconds",
        ),
        (
            "[security]\nconfirm_timeout_seconds = 4000\n",
            "confirm_timeout_seconds",
        ),
        (
            "[security.sandbox]\ntimeout_seconds = 0\n",
            "timeout_seconds",
        ),
        ("[security.sandbox]\ncpus = 0.0\n", "cpus"),
        ("[web]\nsession_ttl_hours = 0\n", "session_ttl_hours"),
        ("[web]\nui_dir = \"\"\n", "ui_dir"),
        ("[web]\npublic_origin = \"ftp://x\"\n", "public_origin"),
        ("[web]\nbind = \"0.0.0.0:7878\"\n", "allow_remote"),
        (
            "[telegram]\nenabled = true\nallowed_user_ids = [42]\n",
            "agent.allowed_users",
        ),
        ("[[mcp_servers]]\nname = \"a b\"\ncommand = \"x\"\n", "name"),
        ("[[mcp_servers]]\nname = \"s\"\ncommand = \"\"\n", "command"),
        // `[streamer].http` được validate cả khi tắt — route proxy signaling (D33.8)
        // đọc nó bất kể `enabled`, lỗi địa chỉ phải nổi lên lúc nạp.
        ("[streamer]\nhttp = \"\"\n", "[streamer].http"),
        ("[streamer]\nhttp = \"127.0.0.1\"\n", "[streamer].http"),
        (
            "[streamer]\nhttp = \"127.0.0.1:9dbd5\"\n",
            "[streamer].http",
        ),
        (
            "[streamer]\nhttp = \"http://127.0.0.1:8765\"\n",
            "[streamer].http",
        ),
        (
            "[streamer]\nhttp = \"127.0.0 .1:8765\"\n",
            "[streamer].http",
        ),
    ];
    for (body, needle) in cases {
        let (_dir, path) = write_config(body);
        let err = Config::load(&path).unwrap_err();
        match err {
            ConfigError::Invalid(message) => {
                assert!(
                    message.contains(needle),
                    "thông báo `{message}` phải nhắc `{needle}` (body: {body})"
                );
            }
            other => panic!("body {body} phải là Invalid, nhận {other:?}"),
        }
    }
}

#[test]
fn streamer_http_host_port_is_accepted_even_when_disabled() {
    for address in ["127.0.0.1:8765", "camera-no:8765", "[::1]:8765"] {
        // Tắt vẫn parse được — địa chỉ hợp lệ không được bị chặn oan.
        let body = format!("[streamer]\nhttp = \"{address}\"\n");
        let (dir, path) = write_config(&body);
        let config = Config::load(&path).unwrap();
        assert_eq!(config.streamer.http, address);
        drop(dir);
    }
}

#[test]
fn fallback_profiles_referencing_existing_profiles_are_accepted() {
    let body = "
[llm]
fallback_profiles = [\"default\", \"spare\"]
small_model = \"m-re\"

[[llm.providers]]
name = \"spare\"
provider = \"openai_compat\"
model = \"m-2\"
base_url = \"http://localhost:11434/v1\"
api_key_env = \"\"
";
    let (dir, path) = write_config(body);
    let config = Config::load(&path).unwrap();
    assert_eq!(config.llm.fallback_profiles, ["default", "spare"]);
    assert_eq!(config.llm.small_model.as_deref(), Some("m-re"));
    drop(dir);
}

#[test]
fn reasoning_effort_valid_values_are_accepted() {
    for effort in ["low", "medium", "high"] {
        let body = format!("[llm]\nreasoning_effort = \"{effort}\"\n");
        let (dir, path) = write_config(&body);
        let config = Config::load(&path).unwrap();
        assert_eq!(config.llm.reasoning_effort.as_deref(), Some(effort));
        drop(dir);
    }
    // Không đặt ⇒ None, không lỗi.
    let (dir, path) = write_config("[llm]\n");
    let config = Config::load(&path).unwrap();
    assert_eq!(config.llm.reasoning_effort, None);
    drop(dir);
}

#[test]
fn defaults_are_valid_and_public_origin_is_normalized() {
    let mut config = Config::default();
    config.validate().expect("cấu hình mặc định phải hợp lệ");
    assert_eq!(config.web.public_origin, "http://127.0.0.1:7878");

    let (_dir, path) = write_config("[web]\npublic_origin = \"https://agent.example.com/\"\n");
    let loaded = Config::load(&path).unwrap();
    assert_eq!(loaded.web.public_origin, "https://agent.example.com");
    assert_eq!(loaded.web.bind.to_string(), "127.0.0.1:7878");
}

#[test]
fn tilde_is_expanded_in_paths() {
    let home = std::env::var("HOME").unwrap();
    let (_dir, path) =
        write_config("[data]\ndir = \"~/bean-test\"\n[agent]\nworkspace = \"/tmp/ws\"\n");
    let loaded = Config::load(&path).unwrap();
    assert_eq!(loaded.data.dir, PathBuf::from(&home).join("bean-test"));
    assert_eq!(loaded.agent.workspace, PathBuf::from("/tmp/ws"));
}

#[test]
fn web_ui_dir_is_optional_and_tilde_is_expanded() {
    // Không đặt ⇒ `None` — binary dùng bản UI nhúng (mục 11.3).
    let mut config = Config::default();
    config.validate().unwrap();
    assert!(config.web_ui_dir().is_none());

    let home = std::env::var("HOME").unwrap();
    let (_dir, path) =
        write_config("[web]\nui_dir = \"~/bean/ui\"\n[agent]\nworkspace = \"/tmp/ws\"\n");
    let loaded = Config::load(&path).unwrap();
    assert_eq!(
        loaded.web_ui_dir(),
        Some(Path::new(&home).join("bean/ui").as_path())
    );
}

#[test]
fn searxng_requires_base_url_only_when_web_tools_are_enabled() {
    let mut disabled = Config::default();
    disabled.tools.enabled.retain(|group| group != "web");
    disabled.tools.web_search.provider = WebSearchProvider::Searxng;
    disabled.tools.web_search.base_url = None;
    disabled
        .validate()
        .expect("SearXNG chưa bật thì không cần endpoint");

    let mut enabled = Config::default();
    enabled.tools.web_search.provider = WebSearchProvider::Searxng;
    enabled.tools.web_search.base_url = None;
    let error = enabled.validate().unwrap_err();
    assert!(matches!(error, ConfigError::Invalid(ref message) if message.contains("base_url")));
}

#[test]
fn duplicate_mcp_names_are_rejected() {
    let body = "[[mcp_servers]]\nname = \"dup\"\ncommand = \"a\"\n[[mcp_servers]]\nname = \"dup\"\ncommand = \"b\"\n";
    let (_dir, path) = write_config(body);
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(err, ConfigError::Invalid(ref m) if m.contains("trùng")),
        "nhận {err:?}"
    );
}

#[test]
fn load_or_default_works_without_file() {
    let config = Config::load_or_default(None).unwrap();
    assert_eq!(config.llm.provider.as_str(), "anthropic");
    assert!(config.telegram.token_env.contains("TELEGRAM"));
}

// ---------------------------------------------------------------------------
// M23 — `[[infra_scope]]` + `[security_scan]` (kiểm ở tầng load config)
// ---------------------------------------------------------------------------

use bean_types::AgentRelation;
use bean_types::config::{
    BROWSER_TOOL_GROUP, KNOWN_TOOL_GROUPS, ScanSandboxConfig, ScanScopeEntry, ScanTargetKind,
    SecurityScanConfig,
};

fn scope_entry(kind: ScanTargetKind, value: &str) -> ScanScopeEntry {
    ScanScopeEntry {
        kind,
        value: value.to_string(),
        label: String::new(),
    }
}

/// Mặc định (và cấu hình mẫu) phải là **fail-closed**: scope rỗng, quét tắt.
#[test]
fn infra_scope_is_empty_by_default() {
    let mut config = Config::default();
    assert!(
        config.infra_scope.is_empty(),
        "mặc định KHÔNG được cho phép quét gì cả"
    );
    assert!(!config.security_scan.enabled);
    config
        .validate()
        .expect("scope rỗng là hợp lệ — nghĩa là từ chối mọi thứ");
}

/// Chỉ `ip`/`cidr`; hostname bị từ chối ngay lúc load config.
#[test]
fn hostname_in_infra_scope_is_rejected() {
    let mut config = Config {
        infra_scope: vec![scope_entry(ScanTargetKind::Ip, "mayer.example.com")],
        ..Config::default()
    };
    let err = config.validate().unwrap_err();
    assert!(
        matches!(err, ConfigError::Invalid(ref m) if m.contains("hostname")),
        "nhận {err:?}"
    );
}

#[test]
fn cidr_without_prefix_is_rejected() {
    let mut config = Config {
        infra_scope: vec![scope_entry(ScanTargetKind::Cidr, "192.168.10.0")],
        ..Config::default()
    };
    let err = config.validate().unwrap_err();
    assert!(
        matches!(err, ConfigError::Invalid(ref m) if m.contains("/len")),
        "{err:?}"
    );
}

#[test]
fn cidr_prefix_beyond_address_size_is_rejected() {
    let mut config = Config {
        infra_scope: vec![scope_entry(ScanTargetKind::Cidr, "192.168.10.0/33")],
        ..Config::default()
    };
    let err = config.validate().unwrap_err();
    assert!(
        matches!(err, ConfigError::Invalid(ref m) if m.contains("vượt giới hạn")),
        "{err:?}"
    );
}

#[test]
fn duplicate_infra_scope_entries_are_rejected() {
    let mut config = Config {
        infra_scope: vec![
            scope_entry(ScanTargetKind::Ip, "203.0.113.7"),
            scope_entry(ScanTargetKind::Ip, "203.0.113.7"),
        ],
        ..Config::default()
    };
    let err = config.validate().unwrap_err();
    assert!(
        matches!(err, ConfigError::Invalid(ref m) if m.contains("trùng")),
        "{err:?}"
    );
}

#[test]
fn valid_ipv4_and_ipv6_scope_entries_are_accepted() {
    let mut config = Config {
        infra_scope: vec![
            scope_entry(ScanTargetKind::Cidr, "192.168.10.0/24"),
            scope_entry(ScanTargetKind::Ip, "203.0.113.7"),
            scope_entry(ScanTargetKind::Cidr, "fd00::/8"),
        ],
        ..Config::default()
    };
    config.validate().expect("IP/CIDR hợp lệ phải qua kiểm tra");
}

/// D14.3: scanner không có mạng thì vô dụng ⇒ từ chối cấu hình đó.
#[test]
fn scan_sandbox_without_network_is_rejected() {
    let mut config = Config {
        security_scan: SecurityScanConfig {
            enabled: true,
            sandbox: ScanSandboxConfig {
                network: false,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Config::default()
    };
    let err = config.validate().unwrap_err();
    assert!(
        matches!(err, ConfigError::Invalid(ref m) if m.contains("network")),
        "{err:?}"
    );
}

/// D14.4: chế độ host phải được bật tường minh để không vô tình hạ cấp cách ly.
#[test]
fn host_mode_requires_explicit_allow_host() {
    let mut config = Config {
        security_scan: SecurityScanConfig {
            enabled: true,
            sandbox: ScanSandboxConfig {
                mode: SandboxMode::Host,
                allow_host: false,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Config::default()
    };
    let err = config.validate().unwrap_err();
    assert!(
        matches!(err, ConfigError::Invalid(ref m) if m.contains("allow_host")),
        "{err:?}"
    );

    // Bật tường minh thì qua.
    config.security_scan.sandbox.allow_host = true;
    config
        .validate()
        .expect("bật allow_host tường minh thì hợp lệ");
}

/// M27: `[[qa.suites]]` rỗng là **hợp lệ** (fail-closed ở tầng tool, y hệt D14.1 của M23).
#[test]
fn empty_qa_suites_is_valid() {
    let mut config = Config {
        qa: QaConfig {
            enabled: true,
            ..Default::default()
        },
        ..Config::default()
    };
    config
        .validate()
        .expect("[[qa.suites]] rỗng phải hợp lệ — tool mới tự từ chối mọi lần gọi");
}

/// M27: suite trùng tên, workdir tuyệt đối/`..`, tên sai ký tự, args rỗng ⇒ đều bị chặn.
#[test]
fn invalid_qa_suite_entries_are_rejected() {
    let cases: Vec<(&str, QaSuiteConfig)> = vec![
        (
            "trùng tên",
            QaSuiteConfig {
                name: "core".to_string(),
                runner: QaRunner::CargoTest,
                workdir: String::new(),
                args: vec![],
            },
        ),
        (
            "workdir tuyệt đối",
            QaSuiteConfig {
                name: "core".to_string(),
                runner: QaRunner::CargoTest,
                workdir: "/etc".to_string(),
                args: vec![],
            },
        ),
        (
            "workdir có ..",
            QaSuiteConfig {
                name: "core".to_string(),
                runner: QaRunner::CargoTest,
                workdir: "../ngoai".to_string(),
                args: vec![],
            },
        ),
        (
            "tên sai ký tự",
            QaSuiteConfig {
                name: "core unit; rm -rf".to_string(),
                runner: QaRunner::CargoTest,
                workdir: String::new(),
                args: vec![],
            },
        ),
        (
            "args rỗng",
            QaSuiteConfig {
                name: "core".to_string(),
                runner: QaRunner::CargoTest,
                workdir: String::new(),
                args: vec!["  ".to_string()],
            },
        ),
    ];
    for (label, suite) in cases {
        let mut config = Config {
            qa: QaConfig {
                enabled: true,
                suites: vec![suite],
                ..Default::default()
            },
            ..Config::default()
        };
        if label == "trùng tên" {
            // Cần hai suite cùng tên để kích hoạt nhánh trùng lặp.
            config.qa.suites.push(config.qa.suites[0].clone());
        }
        let err = config.validate().expect_err(&format!("phải chặn: {label}"));
        assert!(
            matches!(err, ConfigError::Invalid(ref m) if m.contains("qa.suites")),
            "{label}: {err:?}"
        );
    }
}

/// M27 (D17.2): cờ mạng **không phải thứ cấu hình tự do** — `validate()` ghi đè theo runner,
/// nên không cấu hình nào trong `[[qa.suites]]` lật ngược được nó.
#[test]
fn qa_network_flag_is_locked_per_runner() {
    // `cargo_test` cần mạng (CARGO_HOME=/tmp trong container `--rm` ⇒ không có cache).
    let mut cargo = Config {
        qa: QaConfig {
            enabled: true,
            suites: vec![QaSuiteConfig {
                name: "core".to_string(),
                runner: QaRunner::CargoTest,
                workdir: String::new(),
                args: vec![],
            }],
            sandbox: QaSandboxConfig {
                // Cố tình khai `network = false` — phải bị ghi đè thành true.
                network: false,
                ..Default::default()
            },
        },
        ..Config::default()
    };
    cargo.validate().expect("cargo_test phải hợp lệ");
    assert!(
        cargo.qa.sandbox.network,
        "cargo_test bị ép mất mạng ⇒ không tải được crate, D17.2 bị vi phạm"
    );

    // `vitest`/`pytest` chạy offline được ⇒ mặc định KHÔNG mạng.
    let mut offline = Config {
        qa: QaConfig {
            enabled: true,
            suites: vec![QaSuiteConfig {
                name: "web".to_string(),
                runner: QaRunner::Vitest,
                workdir: "web".to_string(),
                args: vec![],
            }],
            sandbox: QaSandboxConfig {
                network: true,
                ..Default::default()
            },
        },
        ..Config::default()
    };
    offline.validate().expect("vitest phải hợp lệ");
    assert!(
        !offline.qa.sandbox.network,
        "vitest phải chạy `--network none` — lỡ tay bật mạng là lỗ hổng"
    );
}

/// M27: timeout 0 hoặc image rỗng là cấu hình vô nghĩa ⇒ chặn lúc nạp.
#[test]
fn qa_sandbox_must_be_usable() {
    let base = QaSuiteConfig {
        name: "core".to_string(),
        runner: QaRunner::Pytest,
        workdir: String::new(),
        args: vec![],
    };
    let mut zero_timeout = Config {
        qa: QaConfig {
            enabled: true,
            suites: vec![base.clone()],
            sandbox: QaSandboxConfig {
                timeout_seconds: 0,
                ..Default::default()
            },
        },
        ..Config::default()
    };
    assert!(matches!(
        zero_timeout.validate().unwrap_err(),
        ConfigError::Invalid(ref m) if m.contains("timeout_seconds")
    ));

    let mut empty_image = Config {
        qa: QaConfig {
            enabled: true,
            suites: vec![base],
            sandbox: QaSandboxConfig {
                image: "  ".to_string(),
                ..Default::default()
            },
        },
        ..Config::default()
    };
    assert!(matches!(
        empty_image.validate().unwrap_err(),
        ConfigError::Invalid(ref m) if m.contains("image")
    ));
}

/// Cảnh báo bật nửa chừng (có channel nhưng thiếu chat_id) là cấu hình im lặng — phải chặn.
#[test]
fn half_configured_alert_is_rejected() {
    let mut config = Config {
        security_scan: SecurityScanConfig {
            enabled: true,
            alert_channel: "telegram".to_string(),
            ..Default::default()
        },
        ..Config::default()
    };
    let err = config.validate().unwrap_err();
    assert!(
        matches!(err, ConfigError::Invalid(ref m) if m.contains("alert_chat_id")),
        "{err:?}"
    );

    config.security_scan.alert_chat_id = "123".to_string();
    config.validate().expect("đủ cặp thì hợp lệ");
}
// ---------------------------------------------------------------------------
// M25 — `[[mcp_clients]]` + `[mcp_server]`
// ---------------------------------------------------------------------------

/// Cấu hình M25 hợp lệ tối thiểu: một client `cline` với role `monitor`.
fn mcp_config(extra: &str) -> String {
    format!(
        r#"
[[roles]]
name = "monitor"
tool_tags = ["infra-read", "memory-read"]

[[roles]]
name = "administrator"
tool_tags = ["*"]

[agent]
user_roles = {{ "mcp-client:cline" = "monitor" }}

[[mcp_clients]]
name = "cline"
role = "monitor"

{extra}
"#
    )
}

#[test]
fn valid_mcp_server_config_loads() {
    let (_dir, path) = write_config(&mcp_config("[mcp_server]\nenabled = true\n"));
    let config = Config::load(&path).expect("cấu hình M25 hợp lệ phải nạp được");
    assert!(config.mcp_server.enabled);
    assert!(!config.mcp_server.http_enabled);
    assert_eq!(config.mcp_clients.len(), 1);
    assert_eq!(config.mcp_clients[0].name, "cline");
    assert_eq!(config.mcp_clients[0].role, "monitor");
    assert_eq!(
        Config::mcp_client_identity("cline"),
        "mcp-client:cline".to_string()
    );
    // Tra theo tên dùng cho `[[mcp_clients]]`.
    assert!(config.mcp_client("cline").is_some());
    assert!(config.mcp_client("khong-co").is_none());
}

#[test]
fn mcp_client_without_identity_in_user_roles_is_rejected() {
    // Client có trong `[[mcp_clients]]` nhưng thiếu `mcp-client:<name>` trong
    // `user_roles` ⇒ sẽ là `no-access` và không thấy tool nào. Chặn ngay lúc nạp
    // cấu hình thay vì để người dùng tự tìm ra lúc client không thấy gì.
    let body = mcp_config("[mcp_server]\nenabled = true\n").replace(
        r#"user_roles = { "mcp-client:cline" = "monitor" }"#,
        "user_roles = {}",
    );
    let (_dir, path) = write_config(&body);
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(&err, ConfigError::Invalid(message) if message.contains("mcp-client:cline")),
        "phải báo thiếu identity, nhận {err:?}"
    );
}

#[test]
fn mcp_client_role_must_match_user_roles_and_exist() {
    // Role trong `[[mcp_clients]]` khác role trong `user_roles` ⇒ mâu thuẫn.
    // Thêm một role thật sự tồn tại (`ops`) rồi trỏ `[[mcp_clients]]` sang nó, để
    // nhánh kiểm "mâu thuẫn" chạy được (không vướng nhánh chặn role `administrator`).
    let body = mcp_config("[mcp_server]\nenabled = true\n").replace(
        "[[roles]]\nname = \"administrator\"",
        "[[roles]]\nname = \"ops\"\ntool_tags = [\"infra-read\"]\n\n[[roles]]\nname = \"administrator\"",
    );
    let body = body.replace("role = \"monitor\"", "role = \"ops\"");
    let (_dir, path) = write_config(&body);
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(&err, ConfigError::Invalid(message) if message.contains("khác")),
        "phải báo mâu thuẫn role, nhận {err:?}"
    );

    // Role không tồn tại trong `[[roles]]`.
    let body = mcp_config("").replace("role = \"monitor\"\n", "role = \"khong-co\"\n");
    let (_dir, path) = write_config(&body);
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(&err, ConfigError::Invalid(message) if message.contains("không tồn tại")),
        "phải báo role không tồn tại, nhận {err:?}"
    );
}

#[test]
fn mcp_client_cannot_use_wildcard_admin_role() {
    // Role `administrator` giữ tag `*` — cấp ở đường MCP chỉ gây hiểu nhầm, vì cổng expose
    // vẫn chặn mọi tool ghi/thực thi dù role có bao nhiêu quyền.
    let body = mcp_config("").replace("role = \"monitor\"", "role = \"administrator\"");
    let (_dir, path) = write_config(&body);
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(&err, ConfigError::Invalid(message) if message.contains("read-only")),
        "phải chặn role admin cho MCP client, nhận {err:?}"
    );
}

#[test]
fn enabling_mcp_server_without_clients_is_rejected() {
    // Bật MCP server mà không có client ⇒ không ai xác thực được, chỉ là bề mặt mở.
    let (_dir, path) = write_config(&mcp_config("[mcp_server]\nenabled = true\n"));
    let mut config = Config::load(&path).unwrap();
    config.mcp_clients.clear();
    let err = config.validate().unwrap_err();
    assert!(
        matches!(&err, ConfigError::Invalid(message) if message.contains("mcp-token")),
        "phải nhắc chạy `auth mcp-token add`, nhận {err:?}"
    );
}

#[test]
fn mcp_http_bind_outside_loopback_requires_allow_remote() {
    // Cùng nguyên tắc với `[web]` (mục 15.7): lộ cổng phải là hành động tường minh.
    let body =
        mcp_config("[mcp_server]\nenabled = true\nhttp_enabled = true\nbind = \"0.0.0.0:7879\"\n");
    let (_dir, path) = write_config(&body);
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(&err, ConfigError::Invalid(message) if message.contains("allow_remote")),
        "phải bắt bật allow_remote, nhận {err:?}"
    );

    let body = body.replace(
        "bind = \"0.0.0.0:7879\"",
        "bind = \"0.0.0.0:7879\"\nallow_remote = true",
    );
    let (_dir, path) = write_config(&body);
    Config::load(&path).expect("bật allow_remote thì hợp lệ");
}

#[test]
fn mcp_client_name_must_be_clean() {
    // Tên client nằm trong identity `mcp-client:<name>` và trong path/header ⇒ chặn
    // ký tự lạ để khỏi tạo identity mơ hồ.
    for bad in ["co ten", "co/ten", ""] {
        let body = mcp_config("").replace("name = \"cline\"", &format!("name = \"{bad}\""));
        let (_dir, path) = write_config(&body);
        assert!(
            Config::load(&path).is_err(),
            "tên client `{bad}` phải bị từ chối"
        );
    }
}

#[test]
fn mcp_http_without_rate_limit_is_rejected() {
    // K24: bật transport HTTP (bề mặt có thể công khai) mà tắt trần tần suất thì cấu
    // hình phải chết lúc nạp, không âm thầm chạy không giới hạn.
    let body = mcp_config(
        "[mcp_server]\nenabled = true\nhttp_enabled = true\nrate_limit_per_minute = 0\n",
    );
    let (_dir, path) = write_config(&body);
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(&err, ConfigError::Invalid(message) if message.contains("rate_limit_per_minute")),
        "phải chặn HTTP không giới hạn tần suất, nhận {err:?}"
    );
    // stdio (http_enabled = false) thì `0` vẫn hợp lệ: không có bề mặt từ xa.
    let (_dir, path) = write_config(&mcp_config(
        "[mcp_server]\nenabled = true\nrate_limit_per_minute = 0\n",
    ));
    Config::load(&path).expect("stdio thì không cần trần tần suất");
}

#[test]
fn mcp_rate_limit_defaults_and_overrides() {
    let (_dir, path) = write_config(&mcp_config("[mcp_server]\nenabled = true\n"));
    let config = Config::load(&path).unwrap();
    assert_eq!(config.mcp_server.rate_limit_per_minute, 120);
    assert_eq!(config.mcp_server.rate_limit_ip_multiplier, 5);

    let (_dir, path) = write_config(&mcp_config(
        "[mcp_server]\nenabled = true\nrate_limit_per_minute = 300\nrate_limit_ip_multiplier = 2\n",
    ));
    let config = Config::load(&path).unwrap();
    assert_eq!(config.mcp_server.rate_limit_per_minute, 300);
    assert_eq!(config.mcp_server.rate_limit_ip_multiplier, 2);
}

// ---------------------------------------------------------------------------
// `[[mcp_servers]]` — `call_timeout_seconds` + `inherit_env` (client side)
// ---------------------------------------------------------------------------

/// Cấu hình hợp lệ có đúng một `[[mcp_servers]]` với phần bổ sung do tham số truyền vào.
fn mcp_client_server(extra: &str) -> String {
    format!(
        r#"
[[mcp_servers]]
name = "example"
command = "/usr/local/bin/some-mcp-server"
{extra}
"#
    )
}

#[test]
fn mcp_server_inherits_defaults_for_new_fields() {
    // Cấu hình cũ (không có trường mới) phải nạp được: `None`/`rỗng` là hành vi
    // `env_clear()` nguyên bản, tức không hồi quy về "kế thừa toàn bộ host env".
    let (_dir, path) = write_config(&mcp_client_server(""));
    let config = Config::load(&path).expect("cấu hình cũ không cần trường mới");
    assert_eq!(config.mcp_servers.len(), 1);
    assert_eq!(config.mcp_servers[0].call_timeout_seconds, None);
    assert!(config.mcp_servers[0].inherit_env.is_empty());
}

#[test]
fn mcp_server_accepts_timeout_and_inherit_env() {
    let (_dir, path) = write_config(&mcp_client_server(
        "call_timeout_seconds = 300\ninherit_env = [\"PATH\", \"HOME\", \"DISPLAY\"]\n",
    ));
    let config = Config::load(&path).expect("giá trị hợp lệ phải nạp được");
    assert_eq!(config.mcp_servers[0].call_timeout_seconds, Some(300));
    assert_eq!(
        config.mcp_servers[0].inherit_env,
        vec!["PATH", "HOME", "DISPLAY"]
    );
}

#[test]
fn mcp_server_call_timeout_of_zero_is_rejected() {
    // 0 ⇒ `Duration::ZERO` ⇒ mọi tool call treo tức thì và trả lỗi. Model sẽ tưởng
    // server hỏng rồi thử lại, nên phải chết lúc nạp chứ không phải lúc chạy.
    let (_dir, path) = write_config(&mcp_client_server("call_timeout_seconds = 0\n"));
    let error = Config::load(&path).unwrap_err();
    assert!(
        matches!(&error, ConfigError::Invalid(message) if message.contains("call_timeout_seconds")),
        "{error:?}"
    );
}

#[test]
fn mcp_server_call_timeout_above_ceiling_is_rejected() {
    let (_dir, path) = write_config(&mcp_client_server("call_timeout_seconds = 86400\n"));
    let error = Config::load(&path).unwrap_err();
    assert!(
        matches!(&error, ConfigError::Invalid(message) if message.contains("call_timeout_seconds")),
        "{error:?}"
    );
}

#[test]
fn mcp_server_inherit_env_rejects_names_that_would_panic_command_env() {
    // `Command::env` panic khi tên rỗng / chứa '=' / NUL — phải thành ConfigError.
    for bad in [
        "\"\"",
        "\"A=B\"",
        "\"WITH NUL\\u0000\"",
        "\"HAS-DASH\"",
        "\"9LEAD\"",
    ] {
        let (_dir, path) = write_config(&mcp_client_server(&format!("inherit_env = [{bad}]\n")));
        let error = Config::load(&path).unwrap_err();
        assert!(
            matches!(&error, ConfigError::Invalid(message) if message.contains("inherit_env")),
            "inherit_env = [{bad}] phải bị chặn, nhận: {error:?}"
        );
    }
}

#[test]
fn mcp_server_duplicate_names_are_rejected() {
    // Tên server đi thẳng vào `mcp__<name>__<tool>`: trùng tên ⇒ tool bị đè âm thầm.
    // Kiểm tra này đã có sẵn ở `validate_web_and_channels`; giữ ở đây để chốt hành vi
    // sau khi thêm hai trường mới (rủi ro hồi quy: thêm field mà làm mất validate cũ).
    let (_dir, path) = write_config(&format!(
        "{}{}",
        mcp_client_server(""),
        "\n[[mcp_servers]]\nname = \"example\"\ncommand = \"/usr/local/bin/other\"\n"
    ));
    let error = Config::load(&path).unwrap_err();
    assert!(
        matches!(&error, ConfigError::Invalid(message) if message.contains("trùng")),
        "{error:?}"
    );
}

#[test]
fn mcp_server_empty_command_is_rejected() {
    let (_dir, path) = write_config("\n[[mcp_servers]]\nname = \"broken\"\ncommand = \"  \"\n");
    let error = Config::load(&path).unwrap_err();
    assert!(
        matches!(&error, ConfigError::Invalid(message) if message.contains("command")),
        "{error:?}"
    );
}

// ---------------------------------------------------------------------------
// M26 — `[browser]`
// ---------------------------------------------------------------------------

/// Nhóm `browser` là nhóm hợp lệ (nếu không, file mẫu không nạp được).
#[test]
fn browser_tool_group_is_known() {
    assert!(KNOWN_TOOL_GROUPS.contains(&BROWSER_TOOL_GROUP));
}

/// `[browser].enabled = false` thì KHÔNG validate whitelist — người dùng có thể
/// để sẵn mẫu đang viết rồi bật sau.
#[test]
fn disabled_browser_does_not_validate_origins() {
    let (_dir, path) = write_config("[browser]\nenabled = false\n");
    Config::load(&path).expect("browser tắt thì mẫu sai cũng không chặn");
}

/// Mẫu origin sai khi **bật** browser phải chặn ở tầng config.
#[test]
fn enabled_browser_rejects_malformed_origins() {
    for bad in [
        "dev.internal",             // thiếu scheme
        "https://dev.internal/x",   // có đường dẫn
        "https://u:p@dev.internal", // credential
        "https://*",                // quá rộng
        "https://dev.*.internal",   // wildcard sai vị trí
        "https://dev.internal:abc", // port không phải số
    ] {
        let (_dir, path) = write_config(&format!(
            "[browser]\nenabled = true\nallowed_origins = [\"{bad}\"]\n"
        ));
        let error = Config::load(&path).expect_err("phải chặn mẫu sai");
        assert!(
            matches!(&error, ConfigError::Invalid(m) if m.contains("allowed_origins")),
            "{bad}: {error:?}"
        );
    }
}

/// `max_image_bytes = 0` khiến mọi lần chụp thất bại ⇒ chặn.
#[test]
fn browser_rejects_zero_image_budget() {
    let (_dir, path) = write_config("[browser]\nenabled = true\nmax_image_bytes = 0\n");
    let error = Config::load(&path).expect_err("phải chặn");
    assert!(
        matches!(&error, ConfigError::Invalid(m) if m.contains("max_image_bytes")),
        "{error:?}"
    );
}

/// Mẫu origin hợp lệ phải nạp được.
#[test]
fn enabled_browser_accepts_valid_origins() {
    let (_dir, path) = write_config(
        "[browser]\nenabled = true\nexecutable_path = \"/usr/bin/google-chrome\"\n\
         allowed_origins = [\"http://localhost:3000\", \"https://*.dev.internal\"]\n",
    );
    let config = Config::load(&path).expect("cấu hình hợp lệ phải nạp được");
    assert!(config.browser.enabled);
    assert_eq!(config.browser.allowed_origins.len(), 2);
}

// -------------------------------------------------------------------------
// `[[llm.providers]]` + persist trạng thái LLM (hot-swap provider)
// -------------------------------------------------------------------------

fn llm_with_ollama_profile() -> String {
    "[llm]\n\
     provider = \"anthropic\"\n\
     model = \"claude-sonnet-5\"\n\
     allowed_models = [\"claude-sonnet-5\"]\n\
     api_key_env = \"ANTHROPIC_API_KEY\"\n\
     \n\
     [[llm.providers]]\n\
     name = \"ollama\"\n\
     provider = \"openai_compat\"\n\
     model = \"qwen3:14b\"\n\
     base_url = \"http://localhost:11434/v1\"\n\
     \n\
     [[llm.providers]]\n\
     name = \"openrouter\"\n\
     provider = \"openai_compat\"\n\
     model = \"openai/gpt-5\"\n\
     allowed_models = [\"openai/gpt-5\", \"anthropic/claude-sonnet-5\"]\n\
     api_key_env = \"OPENROUTER_API_KEY\"\n"
        .to_string()
}

#[test]
fn llm_provider_profiles_parse_and_default_profile_leads() {
    let (_dir, path) = write_config(&llm_with_ollama_profile());
    let config = Config::load(&path).expect("profiles hợp lệ phải nạp được");

    let profile_list = config.llm.profiles();
    let names: Vec<&str> = profile_list.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["default", "ollama", "openrouter"]);
    // Profile ngầm định suy đúng từ chính `[llm]`.
    let default = config
        .llm
        .profile(DEFAULT_PROFILE_NAME)
        .expect("default phải tồn tại");
    assert_eq!(default.provider, LlmProviderKind::Anthropic);
    assert_eq!(default.model, "claude-sonnet-5");
    // Profile tường minh giữ nguyên trường.
    let ollama = config.llm.profile("ollama").expect("ollama phải tồn tại");
    assert_eq!(ollama.provider, LlmProviderKind::OpenAiCompat);
    assert_eq!(
        ollama.base_url.as_deref(),
        Some("http://localhost:11434/v1")
    );
    assert!(
        ollama.api_key_env.is_empty(),
        "api_key_env rỗng = không cần key"
    );
    assert_eq!(ollama.max_tokens, 4096, "mặc định max_tokens của profile");
    // allowed_models của profile rỗng ⇒ chỉ model mặc định.
    assert_eq!(
        ollama.effective_allowed_models(),
        vec!["qwen3:14b".to_string()]
    );
    // Profile lạ trả None, không panic.
    assert!(config.llm.profile("khong-ton-tai").is_none());
    // active_profile mặc định (serde skip) coi như "default".
    assert_eq!(config.llm.active_profile_name(), "default");
}

#[test]
fn apply_profile_swaps_fields_and_keeps_providers() {
    let (_dir, path) = write_config(&llm_with_ollama_profile());
    let mut config = Config::load(&path).expect("nạp được");
    let ollama = config.llm.profile("ollama").expect("có ollama");

    config.llm.apply_profile(&ollama);
    assert_eq!(config.llm.provider, LlmProviderKind::OpenAiCompat);
    assert_eq!(config.llm.model, "qwen3:14b");
    assert_eq!(
        config.llm.base_url.as_deref(),
        Some("http://localhost:11434/v1")
    );
    assert_eq!(config.llm.active_profile, "ollama");
    // `providers` không bị mất sau khi apply — vẫn switch tiếp được.
    assert_eq!(config.llm.providers.len(), 2);
    // Lưu ý ngữ nghĩa: profile `default` được SUY từ `[llm]` hiện tại, nên việc
    // "switch về default" sau khi đã apply profile khác là no-op ở tầng này.
    // Router giữ snapshot `[llm]` gốc lúc khởi động để "default" luôn có nghĩa
    // (xem test switch_llm_provider ở bean-core).
    let default = config.llm.profile("default").expect("vẫn có default");
    assert_eq!(default.name, "default");
    assert!(config.llm.profile("openrouter").is_some());
}

#[test]
fn llm_provider_profiles_validate_rejects_bad_names_and_models() {
    struct BadCase {
        body: String,
        needle: &'static str,
    }
    let cases = [
        BadCase {
            body: "[[llm.providers]]\nname = \"default\"\nprovider = \"openai_compat\"\nmodel = \"m\"\n".into(),
            needle: "default",
        },
        BadCase {
            body: "[[llm.providers]]\nname = \"  \"\nprovider = \"openai_compat\"\nmodel = \"m\"\n".into(),
            needle: "name rỗng",
        },
        BadCase {
            body: "[[llm.providers]]\nname = \"a\"\nprovider = \"openai_compat\"\nmodel = \"m\"\n\
                   [[llm.providers]]\nname = \"a\"\nprovider = \"openai_compat\"\nmodel = \"m\"\n"
                .into(),
            needle: "trùng",
        },
        BadCase {
            body: "[[llm.providers]]\nname = \"a\"\nprovider = \"openai_compat\"\nmodel = \"m\"\
                   \nallowed_models = [\"x\"]\n"
                .into(),
            needle: "không nằm trong allowed_models",
        },
        BadCase {
            body: "[[llm.providers]]\nname = \"a\"\nprovider = \"openai_compat\"\nmodel = \"m\"\
                   \nbase_url = \"ftp://nope\"\n"
                .into(),
            needle: "base_url",
        },
    ];
    for case in &cases {
        let body = format!(
            "[llm]\nprovider = \"anthropic\"\nmodel = \"claude-sonnet-5\"\napi_key_env = \"ANTHROPIC_API_KEY\"\n\n{}",
            case.body
        );
        let (_dir, path) = write_config(&body);
        let error = Config::load(&path).expect_err("profile sai phải bị chặn");
        assert!(
            matches!(&error, ConfigError::Invalid(m) if m.contains(case.needle)),
            "{}: {error:?}",
            case.needle
        );
    }
}

fn llm_state_test_config(data_dir: &std::path::Path) -> Config {
    let body = format!(
        "[llm]\n\
         provider = \"anthropic\"\n\
         model = \"claude-sonnet-5\"\n\
         allowed_models = [\"claude-sonnet-5\"]\n\
         api_key_env = \"ANTHROPIC_API_KEY\"\n\
         \n\
         [[llm.providers]]\n\
         name = \"ollama\"\n\
         provider = \"openai_compat\"\n\
         model = \"qwen3:14b\"\
         \nbase_url = \"http://localhost:11434/v1\"\
         \nallowed_models = [\"qwen3:14b\", \"qwen3:32b\"]\n\
         [data]\n\
         dir = \"{}\"\n",
        data_dir.display()
    );
    let (_dir, path) = write_config(&body);
    Config::load(&path).expect("nạp được")
}

#[test]
fn llm_state_round_trip_save_load_apply() {
    let dir = tempfile::tempdir().unwrap();
    let mut restarted = llm_state_test_config(dir.path());

    // Save ở một "phiên" rồi load lại như khi khởi động lần sau.
    LlmState::save(
        &state_path(dir.path()),
        &LlmState {
            profile: "ollama".into(),
            model: "qwen3:32b".into(),
        },
    )
    .expect("ghi state được");
    assert!(state_path(dir.path()).exists());

    assert!(
        apply_persisted_llm_state(&mut restarted, dir.path()),
        "state hợp lệ phải được áp"
    );
    assert_eq!(restarted.llm.provider, LlmProviderKind::OpenAiCompat);
    assert_eq!(restarted.llm.model, "qwen3:32b");
    assert_eq!(
        restarted.llm.base_url.as_deref(),
        Some("http://localhost:11434/v1")
    );
    assert_eq!(restarted.llm.active_profile_name(), "ollama");
    assert_eq!(restarted.llm.providers.len(), 1, "providers không bị mất");
}

#[test]
fn llm_state_missing_file_or_profile_returns_false_and_keeps_config() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = llm_state_test_config(dir.path());

    // Chưa có file state: không áp, không lỗi.
    assert!(!apply_persisted_llm_state(&mut config, dir.path()));
    assert_eq!(config.llm.active_profile_name(), "default");

    // Profile đã bị xoá khỏi bean.toml: state bị bỏ qua, config giữ nguyên.
    LlmState::save(
        &state_path(dir.path()),
        &LlmState {
            profile: "da-xoa".into(),
            model: "m".into(),
        },
    )
    .unwrap();
    assert!(!apply_persisted_llm_state(&mut config, dir.path()));
    assert_eq!(config.llm.provider, LlmProviderKind::Anthropic);

    // File hỏng: warn + bỏ qua (startup không được phép gãy vì file state).
    std::fs::write(state_path(dir.path()), "{ not json").unwrap();
    assert!(!apply_persisted_llm_state(&mut config, dir.path()));
}

#[test]
fn llm_state_disallowed_model_falls_back_to_profile_model() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = llm_state_test_config(dir.path());
    LlmState::save(
        &state_path(dir.path()),
        &LlmState {
            profile: "ollama".into(),
            model: "model-da-bi-xoa-khoi-allowed".into(),
        },
    )
    .unwrap();

    assert!(
        apply_persisted_llm_state(&mut config, dir.path()),
        "profile còn thì vẫn áp"
    );
    assert_eq!(config.llm.active_profile_name(), "ollama");
    assert_eq!(
        config.llm.model, "qwen3:14b",
        "model không allowed ⇒ fallback profile.model"
    );
}

#[test]
fn llm_state_profile_empty_means_default() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = llm_state_test_config(dir.path());
    LlmState::save(
        &state_path(dir.path()),
        &LlmState {
            profile: String::new(),
            model: "claude-sonnet-5".into(),
        },
    )
    .unwrap();

    assert!(apply_persisted_llm_state(&mut config, dir.path()));
    assert_eq!(config.llm.active_profile_name(), "default");
    assert_eq!(config.llm.model, "claude-sonnet-5");
}

// ===== (Hooks `[[hooks]]`) validate section hook pre/post tool use =====

#[test]
fn hooks_valid_entries_parse_with_defaults() {
    let body = "
[[hooks]]
phase = \"pre\"
matcher = \"write_file|edit_file\"
command = \"rustfmt --check workspace\"

[[hooks]]
phase = \"post\"
command = \"echo xong\"
";
    let (_dir, path) = write_config(body);
    let config = Config::load(&path).unwrap();
    assert_eq!(config.hooks.len(), 2);
    assert_eq!(config.hooks[0].phase, bean_types::config::HookPhase::Pre);
    assert_eq!(config.hooks[0].matcher, "write_file|edit_file");
    assert_eq!(
        config.hooks[0].timeout_seconds,
        bean_types::config::DEFAULT_HOOK_TIMEOUT_SECONDS
    );
    // matcher rỗng ⇒ khớp mọi tool; timeout default vẫn 10.
    assert_eq!(config.hooks[1].matcher, "");
    assert_eq!(config.hooks[1].phase, bean_types::config::HookPhase::Post);
}

#[test]
fn hooks_invalid_entries_are_rejected() {
    let cases = [
        (
            "[[hooks]]\nphase = \"pre\"\ncommand = \"\"\n",
            "hooks[0].command",
        ),
        (
            "[[hooks]]\nphase = \"pre\"\ncommand = \"x\"\ntimeout_seconds = 0\n",
            "timeout_seconds",
        ),
        (
            "[[hooks]]\nphase = \"post\"\ncommand = \"x\"\ntimeout_seconds = 61\n",
            "timeout_seconds",
        ),
        ("[[hooks]]\nphase = \"trước\"\ncommand = \"x\"\n", "phase"),
    ];
    for (body, needle) in cases {
        let (_dir, path) = write_config(body);
        let err = Config::load(&path).unwrap_err();
        match err {
            ConfigError::Invalid(message) => {
                assert!(
                    message.contains(needle),
                    "thông báo `{message}` phải nhắc `{needle}` (body: {body})"
                );
            }
            ConfigError::Parse { .. } if needle == "phase" => {}
            other => panic!("body {body} phải là Invalid, nhận {other:?}"),
        }
    }
}

#[test]
fn hooks_unknown_key_is_rejected() {
    let (_dir, path) = write_config("[[hooks]]\nphase = \"pre\"\ncommand = \"x\"\nargv = true\n");
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(err, ConfigError::Parse { .. }),
        "phải là Parse (deny_unknown_fields), nhận {err:?}"
    );
}

// ---------------------------------------------------------------------------
// [hardware] (M39) — mặc định tắt, validate rule cảnh báo
// ---------------------------------------------------------------------------

#[test]
fn hardware_defaults_are_off() {
    let config = Config::default();
    assert!(!config.hardware.enabled, "phải tắt mặc định");
    assert_eq!(config.hardware.sample_interval_seconds, 30);
    assert_eq!(config.hardware.retention_hours, 168);
    assert!(config.hardware.disk_mounts.is_empty());
    assert!(config.hardware.alerts.rules.is_empty());
    assert!(config.hardware.alerts.alert_channel.is_empty());
    // Config mặc định không khai gì vẫn phải validate xanh.
    let mut config = Config::default();
    config.validate().unwrap();
}

#[test]
fn hardware_section_parses_and_validates() {
    let body = r#"
[hardware]
enabled = true
sample_interval_seconds = 15
retention_hours = 336
disk_mounts = ["/"]

[hardware.alerts]
alert_channel = "telegram"
alert_chat_id = "123"

[[hardware.alerts.rules]]
metric = "ram_used_pct"
op = "gt"
threshold = 90.0
for_seconds = 60
severity = "high"

[[hardware.alerts.rules]]
metric = "disk_used_pct"
op = "gt"
threshold = 85.0
severity = "medium"
mount = "/"
"#;
    let (_dir, path) = write_config(body);
    let config = Config::load(&path).unwrap();
    assert!(config.hardware.enabled);
    assert_eq!(config.hardware.sample_interval_seconds, 15);
    assert_eq!(config.hardware.retention_hours, 336);
    assert_eq!(config.hardware.alerts.rules.len(), 2);
    assert_eq!(
        config.hardware.alerts.rules[0].rule_key(),
        "ram_used_pct:-:gt"
    );
    assert_eq!(
        config.hardware.alerts.rules[1].rule_key(),
        "disk_used_pct:/:gt"
    );
    // Mặc định của for_seconds/severity.
    assert_eq!(config.hardware.alerts.rules[1].for_seconds, 300);
    assert_eq!(
        config.hardware.alerts.rules[1].severity,
        bean_types::config::AlertSeverity::Medium
    );
}

#[test]
fn hardware_alerts_rejected_when_hardware_disabled() {
    let body = r#"
[hardware]
enabled = false

[hardware.alerts]
alert_channel = "telegram"
alert_chat_id = "123"

[[hardware.alerts.rules]]
metric = "ram_used_pct"
op = "gt"
threshold = 90.0
"#;
    let (_dir, path) = write_config(body);
    let err = Config::load(&path).unwrap_err();
    assert!(
        format!("{err:?}").contains("enabled = false"),
        "phải chặn alerts khi hardware tắt, nhận {err:?}"
    );
}

#[test]
fn hardware_alert_rules_out_of_range_are_rejected() {
    let rule = |metric: &str, threshold: &str| {
        format!(
            "[hardware]\nenabled = true\n\n[hardware.alerts]\nalert_channel = \"telegram\"\n\
             alert_chat_id = \"1\"\n\n[[hardware.alerts.rules]]\nmetric = \"{metric}\"\n\
             op = \"gt\"\nthreshold = {threshold}\n"
        )
    };
    for (body, needle) in [
        (rule("ram_used_pct", "101.0"), "threshold"),
        (rule("cpu_temp", "200.0"), "threshold"),
        (rule("smart_health", "2.0"), "threshold"),
        (rule("service_down", "5.0"), "threshold"),
        (rule("battery_pct", "-1.0"), "threshold"),
    ] {
        let (_dir, path) = write_config(&body);
        let err = Config::load(&path).unwrap_err();
        assert!(
            matches!(err, ConfigError::Invalid(ref m) if m.contains(needle)),
            "body `{body}` phải bị chặn ở `{needle}`, nhận {err:?}"
        );
    }
}

#[test]
fn hardware_alert_rule_for_seconds_and_duplicates_are_rejected() {
    // for_seconds ngoài 1..=86400.
    let long = "[hardware]\nenabled = true\n\n[hardware.alerts]\nalert_channel = \"t\"\n\
        alert_chat_id = \"1\"\n\n[[hardware.alerts.rules]]\nmetric = \"cpu_load\"\nop = \"gt\"\n\
        threshold = 95.0\nfor_seconds = 90000\n";
    let (_dir, path) = write_config(long);
    let err = Config::load(&path).unwrap_err();
    assert!(format!("{err:?}").contains("for_seconds"), "nhận {err:?}");
    // Rule trùng (cùng metric + scope + op + threshold).
    let dup = "[hardware]\nenabled = true\n\n[hardware.alerts]\nalert_channel = \"t\"\n\
        alert_chat_id = \"1\"\n\n[[hardware.alerts.rules]]\nmetric = \"cpu_load\"\nop = \"gt\"\n\
        threshold = 95.0\n\n[[hardware.alerts.rules]]\nmetric = \"cpu_load\"\nop = \"gt\"\n\
        threshold = 95.0\n";
    let (_dir, path) = write_config(dup);
    let err = Config::load(&path).unwrap_err();
    assert!(format!("{err:?}").contains("trùng"), "nhận {err:?}");
}

#[test]
fn hardware_alert_scope_is_validated_per_metric() {
    // disk_used_pct thiếu mount.
    let no_mount = "[hardware]\nenabled = true\n\n[hardware.alerts]\nalert_channel = \"t\"\n\
        alert_chat_id = \"1\"\n\n[[hardware.alerts.rules]]\nmetric = \"disk_used_pct\"\n\
        op = \"gt\"\nthreshold = 90.0\n";
    let (_dir, path) = write_config(no_mount);
    let err = Config::load(&path).unwrap_err();
    assert!(format!("{err:?}").contains("mount"), "nhận {err:?}");
    // service_down khai mount thay vì service.
    let wrong_scope = "[hardware]\nenabled = true\n\n[hardware.alerts]\nalert_channel = \"t\"\n\
        alert_chat_id = \"1\"\n\n[[hardware.alerts.rules]]\nmetric = \"service_down\"\n\
        op = \"gt\"\nthreshold = 0.0\nmount = \"/\"\n";
    let (_dir, path) = write_config(wrong_scope);
    let err = Config::load(&path).unwrap_err();
    assert!(format!("{err:?}").contains("service"), "nhận {err:?}");
    // Có rule nhưng thiếu channel/chat.
    let no_channel = "[hardware]\nenabled = true\n\n[hardware.alerts]\n\n\
        [[hardware.alerts.rules]]\nmetric = \"cpu_load\"\nop = \"gt\"\nthreshold = 95.0\n";
    let (_dir, path) = write_config(no_channel);
    let err = Config::load(&path).unwrap_err();
    assert!(format!("{err:?}").contains("alert_channel"), "nhận {err:?}");
}

#[test]
fn hardware_sample_interval_and_retention_bounds_are_validated() {
    let body = |interval: &str| {
        format!("[hardware]\nenabled = true\nsample_interval_seconds = {interval}\n")
    };
    for interval in ["5", "0", "3601"] {
        let (_dir, path) = write_config(&body(interval));
        let err = Config::load(&path).unwrap_err();
        assert!(
            format!("{err:?}").contains("sample_interval_seconds"),
            "interval {interval} phải bị chặn, nhận {err:?}"
        );
    }
    let body =
        |retention: &str| format!("[hardware]\nenabled = true\nretention_hours = {retention}\n");
    for retention in ["1", "24", "8761"] {
        let (_dir, path) = write_config(&body(retention));
        let err = Config::load(&path).unwrap_err();
        assert!(
            format!("{err:?}").contains("retention_hours"),
            "retention {retention} phải bị chặn, nhận {err:?}"
        );
    }
}

#[test]
fn hardware_unknown_key_and_unknown_metric_are_rejected() {
    let (_dir, path) = write_config("[hardware]\nenabled = true\nfan_speed = 100\n");
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(err, ConfigError::Parse { .. }),
        "deny_unknown_fields phải chặn key lạ, nhận {err:?}"
    );
    // Metric lạ bị serde từ chối (enum cố định) — không thể cấu hình metric tự chế.
    let (_dir, path) = write_config(
        "[hardware]\nenabled = true\n\n[hardware.alerts]\nalert_channel = \"t\"\n\
         alert_chat_id = \"1\"\n\n[[hardware.alerts.rules]]\nmetric = \"voltage\"\n\
         op = \"gt\"\nthreshold = 1.0\n",
    );
    let err = Config::load(&path).unwrap_err();
    assert!(matches!(err, ConfigError::Parse { .. }), "nhận {err:?}");
}

// ---------------------------------------------------------------------------
// M40 — `[[roles]]` provider/model: model chuyên trách theo role (D37)
// ---------------------------------------------------------------------------

/// Config tối thiểu cho test role LLM: một profile phụ `cheap` + role `qa`.
fn role_llm_config(role_extra: &str) -> String {
    format!(
        r#"
[[llm.providers]]
name = "cheap"
provider = "openai_compat"
model = "m-re"
allowed_models = ["m-re", "m-extra"]
base_url = "http://localhost:11434/v1"
api_key_env = ""

[[roles]]
name = "qa"
tool_tags = ["*"]
{role_extra}
"#
    )
}

#[test]
fn role_provider_must_reference_existing_profile() {
    let body = role_llm_config("provider = \"khong-ton-tai\"\n");
    let (_dir, path) = write_config(&body);
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(&err, ConfigError::Invalid(message) if message.contains("khong-ton-tai")),
        "phải báo profile không tồn tại, nhận {err:?}"
    );
}

#[test]
fn role_model_must_be_in_profile_allowed_models() {
    let body = role_llm_config("provider = \"cheap\"\nmodel = \"m-lac\"\n");
    let (_dir, path) = write_config(&body);
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(&err, ConfigError::Invalid(message) if message.contains("m-lac")),
        "phải báo model ngoài allowed_models, nhận {err:?}"
    );
}

#[test]
fn role_empty_provider_or_model_is_rejected() {
    for (field, value) in [("provider", "provider"), ("model", "model")] {
        let body = role_llm_config(&format!("{field} = \"  \"\n"));
        let (_dir, path) = write_config(&body);
        let err = Config::load(&path).unwrap_err();
        assert!(
            matches!(&err, ConfigError::Invalid(message) if message.contains(&format!("`qa`.{field} rỗng"))),
            "{field} rỗng phải bị chặn với thông báo nhắc `qa.{value}`, nhận {err:?}"
        );
    }
}

#[test]
fn role_provider_without_model_is_accepted() {
    // provider khai nhưng bỏ model ⇒ dùng model mặc định của profile — không cần
    // nhắc lại model trong allowed_models vì chính nó sinh ra từ profile.
    let body = role_llm_config("provider = \"cheap\"\n");
    let (dir, path) = write_config(&body);
    let config = Config::load(&path).unwrap();
    assert_eq!(config.roles[0].provider.as_deref(), Some("cheap"));
    assert_eq!(config.roles[0].model, None);
    drop(dir);
}

#[test]
fn role_model_without_provider_validates_against_default_profile() {
    // Không khai provider ⇒ profile "default" = `[llm]` gốc: model mặc định
    // `claude-sonnet-5` hợp lệ, model khác bị chặn.
    let body = role_llm_config("model = \"claude-sonnet-5\"\n");
    let (dir, path) = write_config(&body);
    let config = Config::load(&path).unwrap();
    assert_eq!(config.roles[0].model.as_deref(), Some("claude-sonnet-5"));
    drop(dir);

    let body = role_llm_config("model = \"m-khac\"\n");
    let (_dir, path) = write_config(&body);
    let err = Config::load(&path).unwrap_err();
    assert!(
        matches!(&err, ConfigError::Invalid(message) if message.contains("m-khac")),
        "model lạ trên profile default phải bị chặn, nhận {err:}"
    );
}

// ---------------------------------------------------------------------------
// M41 — tách biệt nghĩa vụ kế toán: `finance-write` không được cấp cùng
// dev-write/infra-scan/infra-read (D38.1)
// ---------------------------------------------------------------------------

#[test]
fn finance_write_cannot_be_combined_with_code_or_infra_tags() {
    for conflict in ["dev-write", "infra-scan", "infra-read"] {
        let body = format!(
            "[[roles]]\nname = \"bookkeeper\"\ntool_tags = [\"finance-write\", \"{conflict}\"]\n"
        );
        let (_dir, path) = write_config(&body);
        let err = Config::load(&path).unwrap_err();
        assert!(
            matches!(&err, ConfigError::Invalid(message)
                if message.contains("finance-write") && message.contains(conflict)),
            "finance-write + {conflict} phải bị chặn, nhận {err:}"
        );
    }
}

#[test]
fn finance_write_standalone_role_is_accepted() {
    // Role chuyên trách kế toán (đúng thiết kế D38.1) và role chỉ đọc sổ cùng
    // dev-read đều hợp lệ — chỉ cấm khi finance-write gặp tag code/hạ tầng.
    let body = "[[roles]]\nname = \"bookkeeper\"\ntool_tags = [\"finance-read\", \"finance-write\"]\n\
        \n[[roles]]\nname = \"reviewer\"\ntool_tags = [\"dev-read\", \"finance-read\"]\n";
    let (_dir, path) = write_config(body);
    Config::load(&path).expect("role kế toán chuyên trách phải hợp lệ");
}

#[test]
fn wildcard_role_is_exempt_from_finance_separation() {
    // Role `*` (administrator) giữ mọi quyền theo định nghĩa — không bị chặn oan.
    let body = "[[roles]]\nname = \"administrator\"\ntool_tags = [\"*\"]\n";
    let (_dir, path) = write_config(body);
    Config::load(&path).expect("role wildcard phải hợp lệ");
}

// ---------------------------------------------------------------------------
// M42 — tách biệt nghĩa vụ pháp lý: `legal-draft` không được cấp cùng
// finance-write / dev-write / infra-scan / infra-read (D39.1)
// ---------------------------------------------------------------------------

#[test]
fn legal_draft_cannot_be_combined_with_finance_code_or_infra_tags() {
    for conflict in ["finance-write", "dev-write", "infra-scan", "infra-read"] {
        let body =
            format!("[[roles]]\nname = \"legal\"\ntool_tags = [\"legal-draft\", \"{conflict}\"]\n");
        let (_dir, path) = write_config(&body);
        let err = Config::load(&path).unwrap_err();
        assert!(
            matches!(&err, ConfigError::Invalid(message)
                if message.contains("legal-draft") && message.contains(conflict)),
            "legal-draft + {conflict} phải bị chặn, nhận {err:}"
        );
    }
}

#[test]
fn legal_draft_standalone_role_is_accepted() {
    // Role pháp lý chuyên trách (đúng thiết kế D39.1) và role chỉ đọc hồ sơ cùng
    // finance-read (kết hợp kiểm tra chứng từ với sổ) đều hợp lệ — chỉ cấm khi
    // legal-draft gặp tag ghi sổ/code/hạ tầng.
    let body = "[[roles]]\nname = \"legal\"\ntool_tags = [\"legal-read\", \"legal-draft\"]\n\
        \n[[roles]]\nname = \"compliance-reader\"\ntool_tags = [\"legal-read\", \"finance-read\"]\n";
    let (_dir, path) = write_config(body);
    Config::load(&path).expect("role pháp lý chuyên trách phải hợp lệ");
}

#[test]
fn wildcard_role_is_exempt_from_legal_separation() {
    // Role `*` (administrator) giữ mọi quyền theo định nghĩa — không bị chặn oan.
    let body = "[[roles]]\nname = \"administrator\"\ntool_tags = [\"*\"]\n";
    let (_dir, path) = write_config(body);
    Config::load(&path).expect("role wildcard phải hợp lệ");
}

// ---------------------------------------------------------------------------
// D40 — tách biệt nghĩa vụ CRM: `crm-write` không được cấp cùng
// dev-write / infra-read / infra-scan
// ---------------------------------------------------------------------------

#[test]
fn crm_write_cannot_be_combined_with_code_or_infra_tags() {
    for conflict in ["dev-write", "infra-read", "infra-scan"] {
        let body =
            format!("[[roles]]\nname = \"crm\"\ntool_tags = [\"crm-write\", \"{conflict}\"]\n");
        let (_dir, path) = write_config(&body);
        let err = Config::load(&path).unwrap_err();
        assert!(
            matches!(&err, ConfigError::Invalid(message)
                if message.contains("crm-write") && message.contains(conflict)),
            "crm-write + {conflict} phải bị chặn, nhận {err:}"
        );
    }
}

#[test]
fn wildcard_role_is_exempt_from_crm_separation() {
    // Role `*` (administrator) giữ mọi quyền theo định nghĩa — có cả `crm-write`
    // bên cạnh wildcard vẫn hợp lệ, không bị chặn oan.
    let body = "[[roles]]\nname = \"administrator\"\ntool_tags = [\"*\", \"crm-write\"]\n";
    let (_dir, path) = write_config(body);
    Config::load(&path).expect("role wildcard + crm-write phải hợp lệ");
}

#[test]
fn crm_read_standalone_role_is_accepted() {
    // Role chỉ đọc danh bạ CRM là đúng thiết kế D40 — không đụng nghĩa vụ ghi nào.
    let body = "[[roles]]\nname = \"crm-reader\"\ntool_tags = [\"crm-read\"]\n";
    let (_dir, path) = write_config(body);
    Config::load(&path).expect("role chỉ đọc CRM phải hợp lệ");
}

#[test]
fn review_row_requires_test_run_not_just_read() {
    // 2026-12-19: role chỉ đọc không chạy test (designer: `dev-read` +
    // `memory-read` — D43.4 đã tách infra-read cho ops) là người làm việc —
    // phải nằm hàng thực thi (Manages), không phải hàng review. Four-eyes cần
    // khả năng KIỂM CHỨNG (`test-run`), đọc code một mình không đủ tư cách duyệt.
    let body = "[[roles]]\nname = \"designer\"\n\
        tool_tags = [\"dev-read\", \"memory-read\"]\n\
        \n[[roles]]\nname = \"qa\"\n\
        tool_tags = [\"dev-read\", \"test-run\"]\n";
    let (_dir, path) = write_config(body);
    let config = Config::load(&path).expect("role designer + qa phải hợp lệ");
    let relation = |name: &str| {
        config
            .roles
            .iter()
            .find(|role| role.name == name)
            .expect("role phải được nạp")
            .relation()
    };
    assert_eq!(relation("designer"), AgentRelation::Manages);
    assert_eq!(relation("qa"), AgentRelation::Reviews);
}

#[test]
fn read_only_infra_and_billing_roles_are_observers() {
    // D43.6: hàm kiểm soát độc lập — ops (vận hành production), monitor (giám
    // sát), tài chính (soi chi phí) — quan sát chứ không sản xuất: hàng giữa
    // của sơ đồ, đường dispatch thường (không nét đôi review của qa).
    let body = "[[roles]]\nname = \"ops\"\ntool_tags = [\"infra-read\"]\n\
        \n[[roles]]\nname = \"monitor\"\n\
        tool_tags = [\"infra-read\", \"memory-read\", \"hardware-read\"]\n\
        \n[[roles]]\nname = \"finance\"\ntool_tags = [\"billing-read\"]\n\
        \n[[roles]]\nname = \"dev\"\ntool_tags = [\"dev-write\", \"infra-read\"]\n";
    let (_dir, path) = write_config(body);
    let config = Config::load(&path).expect("roles phải hợp lệ");
    let relation = |name: &str| {
        config
            .roles
            .iter()
            .find(|role| role.name == name)
            .expect("role phải được nạp")
            .relation()
    };
    assert_eq!(relation("ops"), AgentRelation::Observes);
    assert_eq!(relation("monitor"), AgentRelation::Observes);
    assert_eq!(relation("finance"), AgentRelation::Observes);
    // Role vừa ghi vừa đọc hạ tầng là người làm, không phải observer.
    assert_eq!(relation("dev"), AgentRelation::Manages);
}

#[test]
fn direct_to_user_tag_puts_role_in_the_direct_tier() {
    // D39.6: tag kiến trúc `direct-to-user` — role pháp lý trực trật, làm việc
    // qua người quản trị như bảo mật. Suy relation từ tag, không từ tên role.
    let body = "[[roles]]\nname = \"legal\"\n\
        tool_tags = [\"legal-read\", \"legal-draft\", \"direct-to-user\"]\n\
        \n[[roles]]\nname = \"legal-qua-manager\"\n\
        tool_tags = [\"legal-read\", \"legal-draft\"]\n";
    let (_dir, path) = write_config(body);
    let config = Config::load(&path).expect("role pháp lý trực trật phải hợp lệ");
    let relation = |name: &str| {
        config
            .roles
            .iter()
            .find(|role| role.name == name)
            .expect("role phải được nạp")
            .relation()
    };
    assert_eq!(relation("legal"), AgentRelation::AlertsDirectly);
    // Không có tag ⇒ vẫn do Manager điều phối (hành vi cũ không đổi).
    assert_eq!(relation("legal-qua-manager"), AgentRelation::Manages);
}
