//! Input handling — đọc từ stdin (pipe hoặc interactive).

use anyhow::{Context, Result};
use rustyline::DefaultEditor;
use rustyline::error::ReadlineError;

use super::types::{PROMPT, SharedLines};

/// Đọc stdin cho chế độ pipe — đọc hết vào VecDeque một lần.
pub(super) async fn read_piped_lines() -> Result<SharedLines> {
    use tokio::io::AsyncReadExt;
    let mut input = String::new();
    tokio::io::stdin()
        .read_to_string(&mut input)
        .await
        .context("đọc stdin thất bại")?;
    Ok(std::sync::Arc::new(tokio::sync::Mutex::new(
        input.lines().map(str::to_string).collect(),
    )))
}

/// Đọc một dòng từ readline trong chế độ interactive.
pub(super) fn read_interactive_line(editor: &mut DefaultEditor) -> Result<Option<String>> {
    match editor.readline(PROMPT) {
        Ok(line) => {
            let trimmed = line.trim();
            if !trimmed.is_empty() && trimmed != "/exit" {
                editor.add_history_entry(&line).ok();
            }
            Ok(Some(line))
        }
        Err(ReadlineError::Interrupted | ReadlineError::Eof) => Ok(None),
        Err(error) => Err(error).context("đọc terminal thất bại"),
    }
}

/// Đọc một dòng từ pipe mode — pop từ SharedLines.
pub(super) async fn read_piped_line(lines: &SharedLines) -> Option<String> {
    lines.lock().await.pop_front()
}
