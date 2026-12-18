//! Test nhóm tool git chỉ đọc qua `CapWorkspace` thật (M45, D42 — agents.md mục 7.3).
//!
//! Repo dựng bằng `Command` argv cố định (không shell, không phụ thuộc git config
//! toàn cục: `-c user.email/…` + chặn config hệ thống). Thiếu git binary ⇒ bỏ qua
//! sớm bằng `return`, không panic.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use bean_security::CapWorkspace;
use bean_tools::ToolCtx;
use bean_tools::ToolRegistry;
use bean_tools::builtin::git_tools;
use bean_types::Risk;
use tokio_util::sync::CancellationToken;

/// Chạy git trong `dir` với argv cố định; config toàn cục bị chặn để test dứt khoát
/// khỏi phụ thuộc máy. Panic chỉ dùng để đánh dấu lỗi setup, sau khi đã xác nhận
/// `git --version` chạy được.
fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .unwrap_or_else(|err| panic!("git {:?} không chạy được: {err}", args));
    assert!(
        out.status.success(),
        "git {:?} thất bại: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Dựng repo tối giản: commit gốc `a.txt` = "gốc\n", thay working tree thành
/// "đã sửa\n", stage lại "đã sửa\n" ⇒ working tree sạch so với index, index khác HEAD.
fn setup_repo(dir: &tempfile::TempDir) {
    let root = dir.path();
    git(root, &["init"]);
    std::fs::write(root.join("a.txt"), "gốc\n").unwrap();
    git(root, &["add", "a.txt"]);
    git(
        root,
        &[
            "-c",
            "user.email=t@t",
            "-c",
            "user.name=t",
            "commit",
            "-m",
            "gốc",
        ],
    );
    std::fs::write(root.join("a.txt"), "nội dung mới\n").unwrap();
}

fn git_registry(dir: &tempfile::TempDir) -> ToolRegistry {
    let ws = Arc::new(CapWorkspace::open(dir.path().to_path_buf()).unwrap());
    let mut reg = ToolRegistry::with_workspace(ws);
    for t in git_tools() {
        reg.register(t).unwrap();
    }
    reg
}

fn ctx_of(reg: &ToolRegistry) -> ToolCtx {
    ToolCtx::for_project(
        reg.workspace().unwrap(),
        bean_types::SessionId::new(1),
        CancellationToken::new(),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    )
}

async fn call(
    reg: &ToolRegistry,
    name: &str,
    args: serde_json::Value,
) -> Result<String, bean_tools::ToolError> {
    let tool = reg.get(name).unwrap();
    tool.call(&ctx_of(reg), args).await
}

/// True khi máy có git binary — mọi test thật đều bỏ qua im lặng nếu thiếu.
fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[tokio::test]
async fn status_shows_branch_and_modified_file() {
    if !git_available() {
        eprintln!("bỏ qua: máy không có git");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    setup_repo(&dir);
    let reg = git_registry(&dir);

    let out = call(&reg, "git_status", serde_json::json!({}))
        .await
        .unwrap();
    assert!(out.contains("## "), "thiếu dòng nhánh: {out}");
    assert!(out.contains(" M a.txt"), "thiếu file đã sửa: {out}");
}

#[tokio::test]
async fn diff_unstaged_shows_change() {
    if !git_available() {
        eprintln!("bỏ qua: máy không có git");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    setup_repo(&dir);
    let reg = git_registry(&dir);

    let out = call(&reg, "git_diff", serde_json::json!({})).await.unwrap();
    assert!(out.contains("diff --git"), "thiếu header diff: {out}");
    assert!(out.contains("+nội dung mới"), "thiếu dòng thêm: {out}");
}

#[tokio::test]
async fn diff_staged_vs_unstaged() {
    if !git_available() {
        eprintln!("bỏ qua: máy không có git");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    setup_repo(&dir);
    let reg = git_registry(&dir);

    // Mặc định (unstaged): sau khi stage thì working tree == index ⇒ diff rỗng.
    git(dir.path(), &["add", "a.txt"]);
    let unstaged = call(&reg, "git_diff", serde_json::json!({})).await.unwrap();
    assert!(
        !unstaged.contains("diff --git"),
        "unstaged phải rỗng: {unstaged}"
    );

    // `staged: true` — index so với HEAD ⇒ thấy thay đổi.
    let staged = call(&reg, "git_diff", serde_json::json!({"staged": true}))
        .await
        .unwrap();
    assert!(staged.contains("diff --git"), "thiếu header diff: {staged}");
    assert!(
        staged.contains("+nội dung mới"),
        "thiếu dòng thêm: {staged}"
    );
}

#[tokio::test]
async fn diff_rejects_path_outside_workspace() {
    // Test này không cần git binary: path bị path jail chặn TRƯỚC khi spawn.
    let dir = tempfile::tempdir().unwrap();
    let reg = git_registry(&dir);

    let err = call(
        &reg,
        "git_diff",
        serde_json::json!({"path": "../outside.txt"}),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, bean_tools::ToolError::NotInWorkspace(_)),
        "{err:?}"
    );
}

#[tokio::test]
async fn diff_rejects_path_that_looks_like_flag() {
    let dir = tempfile::tempdir().unwrap();
    let reg = git_registry(&dir);

    let err = call(&reg, "git_diff", serde_json::json!({"path": "--evil"}))
        .await
        .unwrap_err();
    assert!(
        matches!(err, bean_tools::ToolError::InvalidArgs(_)),
        "{err:?}"
    );
}

#[tokio::test]
async fn tools_fail_cleanly_outside_git_repo() {
    if !git_available() {
        eprintln!("bỏ qua: máy không có git");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let reg = git_registry(&dir);

    for name in ["git_status", "git_diff"] {
        let err = call(&reg, name, serde_json::json!({})).await.unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("git repository"),
            "{name} phải báo rõ không phải git repository: {msg}"
        );
    }
}

#[tokio::test]
async fn git_tool_risks_are_safe() {
    let dir = tempfile::tempdir().unwrap();
    let reg = git_registry(&dir);
    let empty = serde_json::json!({});
    assert_eq!(reg.get("git_status").unwrap().risk(&empty), Risk::Safe);
    assert_eq!(reg.get("git_diff").unwrap().risk(&empty), Risk::Safe);
}
