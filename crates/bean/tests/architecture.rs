#![allow(clippy::panic)]
//! Chặn hồi quy kiến trúc trong `bean` CLI (tách composition root khỏi REPL).

use std::path::Path;

fn lines_of(relative: &str) -> usize {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("không đọc được `{relative}`: {error}"));
    text.lines().count()
}

#[test]
fn cli_runtime_wiring_and_chat_stay_separated_and_bounded() {
    let runtime_lines = lines_of("src/runtime.rs");
    let registry_lines = lines_of("src/registry.rs");
    let chat_lines = lines_of("src/chat.rs");
    assert!(
        runtime_lines < 500,
        "src/runtime.rs đã {runtime_lines} dòng (trần 500)"
    );
    assert!(
        registry_lines < 600,
        "src/registry.rs đã {registry_lines} dòng (trần 600)"
    );
    assert!(
        chat_lines < 800,
        "src/chat.rs đã {chat_lines} dòng (trần 800, gồm cả unit tests)"
    );
}
