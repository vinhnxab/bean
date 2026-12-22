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
    
    // Post-SOLID refactor (2026-12): chat.rs → chat_cli/ subdirectory
    let chat_mod_lines = lines_of("src/chat_cli/mod.rs");
    let chat_input_lines = lines_of("src/chat_cli/input.rs");
    let chat_render_lines = lines_of("src/chat_cli/render.rs");
    let chat_types_lines = lines_of("src/chat_cli/types.rs");
    let chat_total = chat_mod_lines + chat_input_lines + chat_render_lines + chat_types_lines;
    
    assert!(
        runtime_lines < 500,
        "src/runtime.rs đã {runtime_lines} dòng (trần 500)"
    );
    assert!(
        registry_lines < 600,
        "src/registry.rs đã {registry_lines} dòng (trần 600)"
    );
    assert!(
        chat_mod_lines < 350,
        "src/chat_cli/mod.rs đã {chat_mod_lines} dòng (trần 350 cho orchestration)"
    );
    assert!(
        chat_total < 800,
        "chat_cli/ tổng {chat_total} dòng (trần 800, gồm mọi module)"
    );
}
