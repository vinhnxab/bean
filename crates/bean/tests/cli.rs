//! Test CLI end-to-end ở mức tiến trình (agents.md mục 21 M1: "`bean chat` chạy").
//!
//! Dùng `env!("CARGO_BIN_EXE_bean")` nên không cần thêm dev-dependency (như `assert_cmd`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write;
use std::process::{Command, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_bean")
}

/// M33: store duy nhất là PostgreSQL — tiến trình `bean` con phải trỏ `BEAN_PG_URL`
/// vào DB test riêng, không được rơi về `~/.bean` thật. Tạo đúng một lần cho cả bộ
/// test (các test song song dùng chung — session độc lập nên không xung đột);
/// không có cluster test (CI) thì trả `None` — test phụ thuộc store tự skip.
fn pg_test_url() -> Option<&'static str> {
    static URL: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    URL.get_or_init(|| {
        // Test `#[tokio::test]` chạy trong runtime tokio — `block_on` từ trong runtime
        // là panic ("Cannot start a runtime from within a runtime"), và thứ tự chạy
        // test quyết định thread nào init OnceLock trước nên đây là race flaky. Chạy
        // toàn bộ init trên thread thường (không runtime) để an toàn với mọi thứ tự.
        std::thread::spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()? // không dựng được runtime
                .block_on(async {
                    // Nối qua Unix socket (`local all all trust` trong setup-db.sh) — TCP
                    // 127.0.0.1 chỉ trust cho `bean_test`, còn lại scram.
                    let base = "postgresql://bean@localhost";
                    let pool = sqlx::postgres::PgPool::connect(&format!(
                        "{base}/postgres?host=/tmp&port=5434"
                    ))
                    .await
                    .ok()?; // không có PostgreSQL test (CI)
                    sqlx::QueryBuilder::<sqlx::Postgres>::new(
                        "DROP DATABASE IF EXISTS \"bean_cli_test\" WITH (FORCE)",
                    )
                    .build()
                    .execute(&pool)
                    .await
                    .ok()?;
                    sqlx::QueryBuilder::<sqlx::Postgres>::new("CREATE DATABASE \"bean_cli_test\"")
                        .build()
                        .execute(&pool)
                        .await
                        .ok()?;
                    pool.close().await;
                    Some(format!("{base}/bean_cli_test?host=/tmp&port=5434"))
                })
        })
        .join()
        .ok() // panic trong thread init ⇒ coi như không có PostgreSQL test
        .flatten()
    })
    .as_deref()
}

/// Skip guard cho test phụ thuộc store: không có PostgreSQL test thì bỏ qua
/// (cùng chính sách với `m16_e2e::create_e2e_db` — serve fail-closed thiếu PG).
fn require_pg_or_skip() -> Option<&'static str> {
    let url = pg_test_url();
    if url.is_none() {
        eprintln!("bỏ qua: không có PostgreSQL test — `bean` fail-closed thiếu PG (M33)");
    }
    url
}

/// Config tạm với `data.dir` riêng cho một lần chạy binary — giữ `TempDir` sống tới
/// khi caller drop. Trả `None` khi caller đã tự truyền `--config` (tự cách ly).
fn isolate_data_dir(args: &[&str]) -> Option<(tempfile::TempDir, std::path::PathBuf)> {
    if args
        .iter()
        .any(|arg| *arg == "--config" || arg.starts_with("--config="))
    {
        return None;
    }
    let dir = tempfile::tempdir().expect("tạo thư mục tạm thất bại");
    let config_path = dir.path().join("bean.toml");
    std::fs::write(
        &config_path,
        format!("[data]\ndir = \"{}\"\n", dir.path().join("data").display()),
    )
    .expect("ghi cấu hình tạm thất bại");
    Some((dir, config_path))
}

/// Chạy binary với stdin cho trước, trả về (mã thoát, stdout, stderr).
fn run_with_stdin(args: &[&str], stdin: &str) -> (i32, String, String) {
    run_with_stdin_env(args, stdin, &[])
}

/// Như `run_with_stdin`, kèm việc **xoá** biến môi trường (phòng khi máy test có sẵn
/// `ANTHROPIC_API_KEY` — test phải độc lập với môi trường đó).
fn run_with_stdin_env(args: &[&str], stdin: &str, env_remove: &[&str]) -> (i32, String, String) {
    // Mỗi lần chạy binary phải có `data.dir` riêng: không truyền `--config` thì bean
    // dùng `~/.bean` thật — các test chạy song song cùng mở một DB gây flake
    // "database is locked" (CI 2026-11-10, known-issues mục 4) và ghi dữ liệu test
    // vào DB production khi chạy test trên máy đã cài Bean.
    let isolated = isolate_data_dir(args);
    let mut command = Command::new(bin());
    if let Some((_, config_path)) = &isolated {
        command.arg("--config").arg(config_path);
    }
    // M33: store duy nhất là PostgreSQL — binary con cần URL DB test (data.dir vẫn
    // là thư mục tạm riêng; session các test độc lập nên dùng chung DB không xung đột).
    if let Some(url) = pg_test_url() {
        command.env("BEAN_PG_URL", url);
    }
    command.args(args);
    for variable in env_remove {
        command.env_remove(variable);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("không chạy được binary Bean");
    child
        .stdin
        .as_mut()
        .expect("stdin phải là pipe")
        .write_all(stdin.as_bytes())
        .expect("ghi stdin thất bại");
    let output = child.wait_with_output().expect("không lấy được output");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

#[test]
fn help_lists_subcommands() {
    let output = Command::new(bin())
        .arg("--help")
        .output()
        .expect("chạy --help thất bại");
    assert!(output.status.success(), "--help phải thoát 0");
    let stdout = String::from_utf8_lossy(&output.stdout);
    for needle in ["chat", "run", "serve", "auth"] {
        assert!(
            stdout.contains(needle),
            "`--help` phải nhắc `{needle}`:\n{stdout}"
        );
    }
}

#[test]
fn version_flag_works() {
    let output = Command::new(bin())
        .arg("--version")
        .output()
        .expect("chạy --version thất bại");
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("bean"));
}

#[test]
fn serve_without_auth_fails_closed_and_auth_requires_tty() {
    // Serve kiểm tra PG (store duy nhất) trước auth — thiếu PostgreSQL test thì
    // sai thông báo lỗi nên phải skip thay vì assert nhầm.
    let Some(url) = require_pg_or_skip() else {
        return;
    };
    // M15.7: `serve` phải từ chối bật web khi chưa có `auth.toml`.
    //
    // Test phải **hermetic**: nếu dùng `data.dir` mặc định thì nó phụ thuộc máy đang
    // chạy — máy đã `auth set-password` ⇒ `serve` đi qua bước kiểm tra auth rồi mới fail
    // ở API key (assertion sai), và máy có sẵn `ANTHROPIC_API_KEY` ⇒ `serve` chạy thật
    // rồi treo. Vì vậy: `data.dir` tạm + API key giả do test tự cấp.
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("bean.toml");
    std::fs::write(
        &config_path,
        format!(
            "[agent]\nworkspace = \"{}\"\n\n[data]\ndir = \"{}\"\n\n[llm]\napi_key_env = \"BEAN_TEST_KEY\"\n",
            dir.path().join("workspace").display(),
            dir.path().join("data").display(),
        ),
    )
    .unwrap();
    let config_arg = format!("--config={}", config_path.display());

    let serve = Command::new(bin())
        .args(["serve", &config_arg])
        .env("BEAN_TEST_KEY", "test-key-dummy")
        .env("BEAN_PG_URL", url)
        .output()
        .expect("chạy serve thất bại");
    assert!(!serve.status.success());
    let serve_stderr = String::from_utf8_lossy(&serve.stderr);
    assert!(
        serve_stderr.contains("auth.toml") || serve_stderr.contains("auth set-password"),
        "serve phải từ chối khi thiếu auth: {serve_stderr}"
    );

    let auth = Command::new(bin())
        .args(["auth", "set-password", &config_arg])
        .output()
        .expect("chạy auth thất bại");
    assert!(!auth.status.success());
    let auth_stderr = String::from_utf8_lossy(&auth.stderr);
    assert!(
        auth_stderr.contains("TTY"),
        "auth set-password phải từ chối khi không có TTY: {auth_stderr}"
    );
}

#[test]
fn chat_without_provider_reports_missing_env_var_clearly() {
    // M2: `chat` không còn echo mode — không có `--fake-llm` và không có API key
    // (mặc định provider `anthropic`, `api_key_env = ANTHROPIC_API_KEY`) phải thoát lỗi
    // với thông báo nêu rõ TÊN biến môi trường (agents.md mục 15.6), không panic.
    let (_code, stdout, stderr) =
        run_with_stdin_env(&["chat"], "xin chào\n/exit\n", &["ANTHROPIC_API_KEY"]);
    let combined = format!("{stdout}{stderr}");
    assert!(
        combined.contains("ANTHROPIC_API_KEY"),
        "phải nêu tên biến môi trường:\n{combined}"
    );
    assert!(
        !combined.contains("panicked"),
        "không được panic:\n{combined}"
    );
}

/// E2E M2: `chat` với provider **thật** (`openai_compat`) trỏ vào mock server local
/// (wiremock chạy trong tiến trình test) — phủ trọn đường config → factory → HTTP → parse,
/// không cần mạng ngoài (agents.md mục 21 M2: "chat với provider thật, 1 lượt, không tool").
#[tokio::test]
async fn chat_with_openai_compat_provider_round_trip() {
    use wiremock::matchers::{body_partial_json, header, method, path};
    use wiremock::{Mock, ResponseTemplate};

    let Some(pg_url) = require_pg_or_skip() else {
        return;
    };

    let server = wiremock::MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("Authorization", "Bearer test-key-123"))
        .and(body_partial_json(serde_json::json!({
            "stream": true,
            "stream_options": { "include_usage": true }
        })))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"Chào bạn, tôi là Bean.\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":7}}\n\n",
                "data: [DONE]\n\n"
            ),
            "text/event-stream",
        ))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("bean.toml");
    std::fs::write(
        &config_path,
        format!(
            "[data]\ndir = \"{}\"\n\n[llm]\nprovider = \"openai_compat\"\nmodel = \"test-model\"\napi_key_env = \"BEAN_TEST_KEY\"\nbase_url = \"{}/v1\"\nmax_tokens = 64\n",
            dir.path().join("data").display(),
            server.uri()
        ),
    )
    .unwrap();

    let config_arg = format!("--config={}", config_path.display());
    let mut child = Command::new(bin())
        .args(["chat", &config_arg])
        .env("BEAN_TEST_KEY", "test-key-123")
        .env("BEAN_PG_URL", pg_url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all("hỏi thử\n/exit\n".as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(output.status.success(), "stderr:\n{stderr}");
    assert!(
        stdout.contains("Chào bạn, tôi là Bean."),
        "phải in phản hồi của provider:\n{stdout}"
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

/// Provider thật trả 500 liên tục → CLI in lỗi provider ra stderr nhưng **không** thoát lỗi
/// (phiên chat vẫn tiếp tục cho tới `/exit`).
#[tokio::test]
async fn chat_survives_provider_error() {
    use wiremock::matchers::method;
    use wiremock::{Mock, ResponseTemplate};

    let Some(pg_url) = require_pg_or_skip() else {
        return;
    };

    let server = wiremock::MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("bean.toml");
    // `[data]` bắt buộc: thiếu thì data.dir rơi về `~/.bean` mặc định — hai test
    // chat song song cùng mở DB thật là nguồn flake "database is locked" (CI).
    std::fs::write(
        &config_path,
        format!(
            "[data]\ndir = \"{}\"\n\n[llm]\nprovider = \"openai_compat\"\nmodel = \"m\"\napi_key_env = \"BEAN_TEST_KEY\"\nbase_url = \"{}/v1\"\nmax_tokens = 64\n",
            dir.path().join("data").display(),
            server.uri()
        ),
    )
    .unwrap();

    let config_arg = format!("--config={}", config_path.display());
    let mut child = Command::new(bin())
        .args(["chat", &config_arg])
        .env("BEAN_TEST_KEY", "k")
        .env("BEAN_PG_URL", pg_url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all("xin chào\n/exit\n".as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();

    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(
        output.status.success(),
        "lỗi provider không được làm hỏng phiên:\n{stderr}"
    );
    assert!(stderr.contains("lỗi provider"), "stderr:\n{stderr}");
    // 500 được retry đủ 3 lần → tổng 4 request (chính sách mục 5).
    assert_eq!(server.received_requests().await.unwrap().len(), 4);
}

#[test]
fn chat_runs_script_from_fake_llm_file() {
    if require_pg_or_skip().is_none() {
        return;
    }
    let dir = tempfile::tempdir().expect("tạo thư mục tạm thất bại");
    let script = dir.path().join("kichban.json");
    std::fs::write(
        &script,
        r#"{"responses":[{"text":"Xin chào từ kịch bản"},{"text":"Tạm biệt"}]}"#,
    )
    .expect("ghi kịch bản thất bại");

    let (code, stdout, stderr) = run_with_stdin(
        &["chat", "--fake-llm", script.to_str().unwrap()],
        "chào\ncảm ơn\n/exit\n",
    );
    assert_eq!(code, 0, "stderr:\n{stderr}");
    assert!(stdout.contains("Xin chào từ kịch bản"), "stdout:\n{stdout}");
    assert!(stdout.contains("Tạm biệt"), "stdout:\n{stdout}");
}

#[test]
fn chat_reports_missing_script_without_panic() {
    let (code, stdout, stderr) =
        run_with_stdin(&["chat", "--fake-llm", "/nonexistent/kichban.json"], "");
    assert_ne!(code, 0, "phải báo lỗi (không panic)");
    let combined = format!("{stdout}{stderr}");
    assert!(
        combined.contains("kịch bản"),
        "phải nêu rõ `--fake-llm`:\n{combined}"
    );
    assert!(
        !combined.contains("panicked"),
        "không được panic:\n{combined}"
    );
}

#[test]
fn chat_rejects_unknown_config_file() {
    let (code, _stdout, stderr) =
        run_with_stdin(&["--config", "/nonexistent/bean.toml", "chat"], "");
    assert_ne!(code, 0, "cấu hình không tồn tại phải là lỗi");
    assert!(stderr.contains("cấu hình"), "stderr:\n{stderr}");
}

/// Regression M3: confirm (tool `Confirm`) ở chế độ pipe không được deadlock —
/// `CliIo::confirm` dùng chung hàng đợi stdin với REPL; nếu vòng lặp REPL giữ
/// MutexGuard xuyên suốt `run_turn` (lỗi mục 22.7) thì confirm chờ khoá vĩnh viễn.
#[tokio::test]
async fn chat_pipe_confirm_for_write_file_does_not_deadlock() {
    use tokio::io::AsyncWriteExt;

    let Some(pg_url) = require_pg_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("kichban.json");
    std::fs::write(
        &script,
        concat!(
            r#"{"responses":[{"tool_calls":[{"id":"c1","name":"write_file","#,
            r#""args":{"path":"kiem-tra.txt","content":"nội dung 🧸"}}],"stop":"tool_use"},"#,
            r#"{"text":"Đã ghi xong","stop":"end_turn"}]}"#
        ),
    )
    .unwrap();

    // data.dir phải nằm trong thư mục tạm: không có `--config` thì data.dir mặc
    // định về `~/.bean` thật — test từng làm rò audit/checkpoint vào data của
    // người dùng (và prune mất checkpoint cũ theo `keep`).
    let data_dir = dir.path().join("data");
    let config = dir.path().join("bean.toml");
    std::fs::write(
        &config,
        format!("[data]\ndir = {}\n", toml_str(&data_dir.to_string_lossy())),
    )
    .unwrap();

    let mut child = tokio::process::Command::new(bin())
        .args([
            "--config",
            config.to_str().unwrap(),
            "chat",
            "--fake-llm",
            script.to_str().unwrap(),
            "--workspace",
            dir.path().join("ws").to_str().unwrap(),
        ])
        .env("BEAN_PG_URL", pg_url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Dòng 2 là câu trả lời "y" cho confirm của write_file.
    child
        .stdin
        .take()
        .unwrap()
        .write_all("tạo file\ny\n/exit\n".as_bytes())
        .await
        .unwrap();

    let output = tokio::time::timeout(std::time::Duration::from_secs(30), child.wait_with_output())
        .await
        .expect("DEADLOCK: chat không thoát trong 30s — confirm chờ khoá stdin vĩnh viễn")
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    assert!(output.status.success(), "stdout:\n{stdout}");
    assert!(stdout.contains("[xác nhận]"), "stdout:\n{stdout}");
    assert!(stdout.contains("Đã ghi xong"), "stdout:\n{stdout}");
    assert!(
        dir.path().join("ws/kiem-tra.txt").exists(),
        "file phải được ghi sau khi cho phép: {stdout}"
    );
}

/// Chuỗi TOML an toàn cho đường dẫn (escape `\\` trước khi bọc `""`).
fn toml_str(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\"))
}

/// M1a one-shot: `bean run -p` in ĐÚNG câu trả lời cuối ra stdout (không lẫn tiến
/// trình tool) và thoát 0. Kịch bản chỉ có text nên stdout phải sạch hoàn toàn.
#[test]
fn run_one_shot_prints_final_text_and_exits_zero() {
    if require_pg_or_skip().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("kichban.json");
    std::fs::write(&script, r#"{"responses":[{"text":"Câu trả lời cuối"}]}"#).unwrap();

    let (code, stdout, stderr) = run_with_stdin(
        &["run", "-p", "chào", "--fake-llm", script.to_str().unwrap()],
        "",
    );
    assert_eq!(code, 0, "stderr:\n{stderr}");
    assert_eq!(
        stdout.trim(),
        "Câu trả lời cuối",
        "stdout chỉ chứa câu trả lời cuối:\n{stdout}"
    );
    assert!(
        !stderr.contains("Câu trả lời cuối"),
        "text cuối không được lặp ở stderr:\n{stderr}"
    );
}

/// M1a one-shot: `--json` in một dòng JSON đúng schema `{ok, session_id, run_id,
/// final, error}` cho script parse (session_id là số, run_id khác rỗng).
#[test]
fn run_one_shot_json_output_is_parseable() {
    if require_pg_or_skip().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("kichban.json");
    std::fs::write(&script, r#"{"responses":[{"text":"kết quả"}]}"#).unwrap();

    let (code, stdout, stderr) = run_with_stdin(
        &[
            "run",
            "-p",
            "việc",
            "--fake-llm",
            script.to_str().unwrap(),
            "--json",
        ],
        "",
    );
    assert_eq!(code, 0, "stderr:\n{stderr}");
    let parsed: serde_json::Value =
        serde_json::from_str(stdout.trim()).expect("stdout phải là JSON hợp lệ");
    assert_eq!(parsed["ok"], serde_json::Value::Bool(true), "{parsed}");
    assert!(parsed["session_id"].is_i64(), "{parsed}");
    assert!(
        parsed["run_id"].as_str().is_some_and(|id| !id.is_empty()),
        "{parsed}"
    );
    assert_eq!(parsed["final"], "kết quả");
    assert!(parsed["error"].is_null(), "{parsed}");
}

/// M1a one-shot fail-safe: chạy không TTY (stdin là pipe) mà model đòi tool
/// `Confirm` (write_file) → **tự TỪ CHỐI**: file không được tạo, lỗi từ chối trở
/// thành tool result nên run vẫn kết thúc 0 với câu trả lời cuối của model.
#[test]
fn run_one_shot_denies_confirm_without_tty() {
    if require_pg_or_skip().is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("kichban.json");
    std::fs::write(
        &script,
        concat!(
            r#"{"responses":[{"tool_calls":[{"id":"c1","name":"write_file","#,
            r#""args":{"path":"khong-duoc.txt","content":"x"}}],"stop":"tool_use"},"#,
            r#"{"text":"Đã bị từ chối"}]}"#
        ),
    )
    .unwrap();

    let ws = dir.path().join("ws");
    let (code, stdout, stderr) = run_with_stdin(
        &[
            "run",
            "-p",
            "ghi file",
            "--fake-llm",
            script.to_str().unwrap(),
            "--workspace",
            ws.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(
        code, 0,
        "từ chối confirm là tool result, không phải lỗi run:\n{stderr}"
    );
    assert!(
        stderr.contains("tự TỪ CHỐI"),
        "stderr phải nói rõ auto-deny:\n{stderr}"
    );
    assert!(stdout.contains("Đã bị từ chối"), "stdout:\n{stdout}");
    assert!(
        !ws.join("khong-duoc.txt").exists(),
        "file KHÔNG được ghi khi bị tự từ chối"
    );
}

#[test]
fn raw_data_dir_uses_toml_and_preserves_spaces() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("bean.toml");
    let data = root.path().join("custom data");
    std::fs::write(
        &config,
        format!("[data]\ndir = '{}' # comment\n", data.display()),
    )
    .unwrap();
    let output = Command::new(bin())
        .arg("--config")
        .arg(config)
        .args(["config", "get", "data.dir", "--raw"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, format!("{}\n", data.display()).as_bytes());
}
