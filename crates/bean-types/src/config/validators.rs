//! Validator dùng chung cho các file validate: giá trị scope, mẫu origin,
//! tên biến môi trường kế thừa và URL `http(s)`.
//!
//! Tách khỏi `validate.rs` theo ranh giới section (trần 600 dòng được test
//! kiến trúc `tests/architecture.rs` đo thật). Các hàm ở đây **thuần dữ liệu**:
//! không biết gì về `Config`, nhận tham số chuỗi và trả lỗi mô tả rõ ràng.

use super::ConfigError;
use super::ScanTargetKind;
use super::error::invalid;

/// Kiểm tra cú pháp một giá trị trong `[[infra_scope]]`.
///
/// Trả `Err(mô tả lỗi)` nếu sai. Cố ý **không** chấp nhận hostname: xem
/// [`ScanTargetKind`].
pub fn validate_scope_value(kind: ScanTargetKind, value: &str) -> Result<(), &'static str> {
    use std::net::IpAddr;
    match kind {
        ScanTargetKind::Ip => match value.parse::<IpAddr>() {
            Ok(_) => Ok(()),
            Err(_) => Err("không phải địa chỉ IP hợp lệ"),
        },
        ScanTargetKind::Cidr => {
            let Some((addr, len)) = value.split_once('/') else {
                return Err("thiếu hậu tố /len");
            };
            let Ok(ip) = addr.parse::<IpAddr>() else {
                return Err("phần địa chỉ không hợp lệ");
            };
            let Ok(len) = len.parse::<u8>() else {
                return Err("độ dài tiền tố /len không phải số");
            };
            let max = if ip.is_ipv4() { 32 } else { 128 };
            if len > max {
                return Err("độ dài tiền tố vượt giới hạn của họ địa chỉ");
            }
            Ok(())
        }
    }
}

/// Kiểm tra một mẫu trong `[browser].allowed_origins` (M26).
///
/// Cùng luật với [`bean-browser`](crate::config) nhưng **viết lại ở đây**,
/// không import từ crate browser: chiều phụ thuộc phải là `types` → `browser`, không
/// bao giờ ngược lại (nếu không, mọi thứ dùng `Config` cũng phải kéo `chromiumoxide`
/// vào). Hai bản phải giữ cùng quy tắc — test ở `bean-browser` chốt hành vi thật.
pub(super) fn validate_origin_pattern(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("mẫu rỗng".into());
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err("thiếu scheme, phải có dạng `scheme://host[:port]`".into());
    };
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https") {
        return Err(format!("scheme `{scheme}` không được phép"));
    }
    if rest.contains('/') {
        return Err("origin không được chứa đường dẫn".into());
    }
    if rest.contains('@') {
        return Err("origin không được chứa credential".into());
    }
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) => {
            let parsed: u16 = port
                .parse()
                .map_err(|_| format!("port `{port}` không phải số"))?;
            if parsed == 0 {
                return Err("port 0 không hợp lệ".into());
            }
            (host, parsed)
        }
        None => (rest, 0),
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty() {
        return Err("thiếu host".into());
    }
    if host.starts_with('*') && !host.starts_with("*.") {
        return Err("wildcard chỉ được dùng dạng `*.host`".into());
    }
    if host.contains('*') && !host.starts_with("*.") {
        return Err(format!(
            "wildcard chỉ được dùng ở label đầu tiên, không phải `{host}`"
        ));
    }
    if host.matches('*').count() > 1 {
        return Err("chỉ nhận tối đa một wildcard".into());
    }
    if host.trim_start_matches("*.").is_empty() {
        return Err("mẫu wildcard `*` trần quá rộng; hãy ghi domain cụ thể".into());
    }
    let _ = port;
    if !host.starts_with('*') {
        let bare = host.trim_matches(|c| c == '[' || c == ']');
        let looks_like_ip = bare.parse::<std::net::IpAddr>().is_ok();
        if !looks_like_ip
            && !bare.split('.').all(|label| {
                !label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            })
        {
            return Err(format!("host `{host}` không phải tên miền hợp lệ"));
        }
    }
    Ok(())
}

/// Kiểm tra một tên biến trong `[[mcp_servers]].inherit_env`.
///
/// `Command::env` **panic** khi tên rỗng hoặc chứa `=`/NUL, và im lặng bỏ qua tên có
/// ký tự lạ trên một số nền tảng. Vì đây là dữ liệu từ file cấu hình của người dùng,
/// phải chết sớm ở tầng config với thông điệp chỉ đường thay vì sập tiến trình.
///
/// Chỉ chấp nhận `[A-Za-z_][A-Za-z0-9_]*` — đúng POSIX, và là tập con của những gì
/// mọi hệ điều hành Bean chạy trên chấp nhận cho tên biến.
pub(super) fn validate_inherited_env_name(server: &str, variable: &str) -> Result<(), ConfigError> {
    let name = variable.trim();
    if name.is_empty() {
        return Err(invalid(format!(
            "[[mcp_servers]].inherit_env của `{server}` có tên biến rỗng"
        )));
    }
    if name.contains('=') || name.contains('\0') {
        return Err(invalid(format!(
            "[[mcp_servers]].inherit_env của `{server}` có tên `{name}` chứa '=' hoặc NUL — không phải tên biến hợp lệ"
        )));
    }
    if !name
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return Err(invalid(format!(
            "[[mcp_servers]].inherit_env của `{server}` có tên `{name}` chứa ký tự ngoài [A-Za-z0-9_]"
        )));
    }
    if name.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return Err(invalid(format!(
            "[[mcp_servers]].inherit_env của `{server}` có tên `{name}` bắt đầu bằng chữ số"
        )));
    }
    Ok(())
}

/// Kiểm tra URL `http(s)` ở mức tối thiểu (M1 chưa cần crate `url`).
pub(super) fn validate_http_url(field: &str, value: &str) -> Result<(), ConfigError> {
    let lowered = value.to_ascii_lowercase();
    let rest = lowered
        .strip_prefix("https://")
        .or_else(|| lowered.strip_prefix("http://"))
        .ok_or_else(|| {
            invalid(format!(
                "{field} phải bắt đầu bằng `http://` hoặc `https://` (đang là `{value}`)"
            ))
        })?;
    if rest.is_empty() || rest.starts_with('/') {
        return Err(invalid(format!("{field} thiếu host (đang là `{value}`)")));
    }
    Ok(())
}
