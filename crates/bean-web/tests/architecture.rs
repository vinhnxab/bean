#![allow(clippy::panic)]
//! Chặn hồi quy kiến trúc trong `bean-web` (đừng để `api_types` phình lại thành God file).

use std::path::Path;

const MODULE_LINE_BUDGET: usize = 650;

fn lines_of(relative: &str) -> usize {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("không đọc được `{relative}`: {error}"));
    text.lines().count()
}

#[test]
fn api_types_modules_stay_under_line_budget() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/api_types");
    let entries = std::fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("không đọc được `{}`: {error}", dir.display()));
    let mut count = 0;
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            count += 1;
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("không đọc được `{}`: {error}", path.display()));
            let lines = text.lines().count();
            assert!(
                lines < MODULE_LINE_BUDGET,
                "`{}` đã {lines} dòng (trần {MODULE_LINE_BUDGET}). Tách theo domain thay vì phình thêm.",
                path.display()
            );
        }
    }
    assert!(
        count >= 10,
        "api_types/ phải giữ các module đã tách theo domain"
    );
    assert!(lines_of("src/api_types/mod.rs") < 100);
}
