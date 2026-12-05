//! Dựng `reqwest::Client` dùng chung cho các provider (agents.md mục 5, 15.6).
//!
//! reqwest 0.13 dùng **rustls** làm backend mặc định — không kéo OpenSSL, đúng yêu cầu
//! agents.md mục 3.1. Header nhạy cảm (API key) không bao giờ được log ở đây.

use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;
use reqwest::Client;

use crate::LlmError;

/// Timeout **tổng** cho một lượt gọi provider (backstop cuối, không cấu hình riêng).
///
/// Số liệu thật 12-2026: endpoint AMD sinh chỉ ~6–11 tok/s (Qwen3.8) — một bước sinh
/// 4k token mất ~6 phút, trần 300s/600s cũ giết đúng những stream hợp lệ này khi
/// model viết dài (đo được nhờ log "lỗi giữa dòng": elapsed 600.004s, stream còn
/// chảy). 1800s ≈ ~20k token ở 11 tok/s — gấp 4× output lớn nhất từng thấy (4.5k);
/// treo thật (không byte nào về) bị [`DEFAULT_READ_TIMEOUT`] chặn ở 180s im lặng.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(1800);

/// Timeout **idle** cho mỗi lần đọc response (kể cả lúc chờ headers).
///
/// reqwest `read_timeout`: đồng hồ reset theo từng chunk body — stream còn chảy
/// thì không bao giờ dính, kết nối chết thì bị ngắt sau 3 phút im lặng thay vì
/// chờ hết trần tổng. Đặt 180s > TTFT lớn nhất quan sát được (144s — lúc prefill
/// + suy luận chưa byte nào về) để không giết nhầm các bước khởi động chậm.
pub const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(180);

/// Trần ký tự khi nhúng body lỗi vào [`LlmError::HttpStatus`].
const MAX_ERROR_BODY_CHARS: usize = 500;
static ERROR_SECRET_PATTERN: OnceLock<Option<Regex>> = OnceLock::new();

/// Tạo `reqwest::Client`: rustls, timeout, connect-timeout và User-Agent riêng.
///
/// # Errors
/// [`LlmError::Config`] khi client không dựng được (hiếm: lỗi khởi tạo TLS backend).
pub fn build_client(timeout: Duration) -> Result<Client, LlmError> {
    Client::builder()
        .user_agent(concat!("bean/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(DEFAULT_READ_TIMEOUT)
        .timeout(timeout)
        .build()
        .map_err(|err| LlmError::Config(format!("không tạo được HTTP client: {err}")))
}

/// Chuyển lỗi `reqwest` thành [`LlmError`] (timeout là một loại riêng để retry biết đường).
#[must_use]
pub fn to_transport_error(err: reqwest::Error) -> LlmError {
    if err.is_timeout() {
        LlmError::Timeout
    } else {
        LlmError::Transport(err.to_string())
    }
}

/// Cắt body lỗi xuống mức an toàn để nhúng vào [`LlmError::HttpStatus`] (giữ ranh giới ký tự).
#[must_use]
pub fn truncate_body(text: &str) -> String {
    let pattern = ERROR_SECRET_PATTERN.get_or_init(|| {
        Regex::new(
            r"(?i)(sk-[A-Za-z0-9_-]{6,}|Bearer\s+[A-Za-z0-9._~+/=-]{6,}|(?:api[_-]?key|access[_-]?token|auth[_-]?token|secret|password|authorization)\s*[:=]\s*[^\s,;]+)",
        )
        .ok()
    });
    let redacted = pattern.as_ref().map_or_else(
        || text.to_string(),
        |regex| regex.replace_all(text, "[REDACTED]").into_owned(),
    );
    if redacted.chars().count() <= MAX_ERROR_BODY_CHARS {
        return redacted;
    }
    let cut: String = redacted.chars().take(MAX_ERROR_BODY_CHARS).collect();
    format!("{cut}… [đã cắt]")
}

/// Đọc header `Retry-After` (giây). Giá trị HTTP-date **không** được hỗ trợ — các provider
/// lớn (Anthropic, OpenAI) đều dùng số giây; giá trị lạ được ghi log rồi bỏ qua.
#[must_use]
pub fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let raw = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    match raw.trim().parse::<u64>() {
        Ok(seconds) => Some(Duration::from_secs(seconds)),
        Err(_) => {
            tracing::debug!(value = raw, "Retry-After không phải số giây — bỏ qua");
            None
        }
    }
}
