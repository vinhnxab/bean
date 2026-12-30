//! Xử lý output tool: cắt ở trần ký tự an toàn UTF-8, dựng preview tham số và
//! vân tay tham số cho sổ chống lặp.

/// Trần ký tự output tool gửi model (mục 6, mục 22.2) — cắt tại ranh giới UTF-8.
const MAX_TOOL_OUTPUT_CHARS: usize = 20_000;

/// Cắt output tool ở tối đa [`MAX_TOOL_OUTPUT_CHARS`] ký tự **tại ranh giới ký tự
/// UTF-8** — cắt theo byte tuỳ ý sẽ panic (mục 22.9) — kèm ghi chú đọc tiếp.
pub(super) fn truncate_output(output: &str) -> String {
    let len = output.chars().count();
    if len <= MAX_TOOL_OUTPUT_CHARS {
        return output.to_string();
    }
    let cut_pos = output
        .char_indices()
        .enumerate()
        .find_map(|(count, (idx, _))| {
            if count >= MAX_TOOL_OUTPUT_CHARS {
                Some(idx)
            } else {
                None
            }
        })
        .unwrap_or(output.len());
    let mut result = output[..cut_pos].to_string();
    result.push_str(&format!(
        "[đã cắt {} ký tự, dùng offset để đọc tiếp]",
        len - MAX_TOOL_OUTPUT_CHARS
    ));
    result
}

/// Preview `k=giá trị` một dòng cho `on_tool_start`/thẻ tool trong UI.
pub(super) fn args_preview(args: &serde_json::Value) -> String {
    match args {
        serde_json::Value::Object(map) => {
            let mut parts = Vec::new();
            for (k, v) in map.iter() {
                let v_str = match v {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                parts.push(format!("{}={}", k, v_str));
            }
            parts.join("; ")
        }
        _ => args.to_string(),
    }
}

/// (D50.1) Tách `purpose` khỏi args của tool call trước khi dùng args cho bất kỳ
/// việc gì. `purpose` là **meta do model viết** cho thẻ xác nhận, không phải tham số:
/// nếu để lại thì (1) deserialize văng `deny_unknown_fields`, (2) `hash_args` chống
/// lặp tính cả chữ purpose — mỗi call một chữ khác nhau nên găng chống lặp vô dụng.
/// Trả `Some` chỉ khi là chuỗi không rỗng sau trim.
pub(super) fn take_purpose(args: &mut serde_json::Value) -> Option<String> {
    // Delegate qua bean-tools (D50.1): một nguồn duy nhất — đường gọi tool MCP tự vệ
    // cũng dùng cùng hàm nên hai phía không bao giờ lệch nhau.
    bean_tools::take_purpose_value(args)
}

/// Vân tay tham số — khoá của sổ chống lặp `(tool, args)` (mục 6).
pub(super) fn hash_args(args: &serde_json::Value) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut s = DefaultHasher::new();
    args.hash(&mut s);
    format!("{:#x}", s.finish())
}

#[cfg(test)]
mod truncate_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::MAX_TOOL_OUTPUT_CHARS;
    use super::truncate_output;

    #[test]
    fn truncate_respects_utf8_boundaries() {
        // Tiếng Việt + emoji (ký tự đa byte) — cắt không được panic và không cắt giữa ký tự.
        let vi = "Xin chào thế giới 🧸 — dấu ệ ư ơ đ 🎏".repeat(1500);
        let out = truncate_output(&vi);
        assert!(out.contains("đã cắt"));
        assert!(out.chars().count() <= MAX_TOOL_OUTPUT_CHARS + 80);

        // Dưới ngưỡng: nguyên vẹn.
        assert_eq!(truncate_output("ngắn 🧸"), "ngắn 🧸");

        // Chuỗi toàn emoji 4 byte: phải cắt đúng tại ranh giới ký tự.
        let emoji = "🧸".repeat(MAX_TOOL_OUTPUT_CHARS + 7);
        let out = truncate_output(&emoji);
        assert!(out.chars().count() >= MAX_TOOL_OUTPUT_CHARS);
        // Phần thân (trước ghi chú) phải parse được thành String hợp lệ (không panic).
        let body: String = out.split("[đã cắt").next().unwrap().to_string();
        assert_eq!(body.chars().count(), MAX_TOOL_OUTPUT_CHARS);
    }
}
