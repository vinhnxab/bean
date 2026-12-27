//! Helper thời gian dùng chung — **một** quy ước RFC3339 cho toàn hệ thống.
//!
//! Timestamp lưu trong PostgreSQL (cột TEXT) và file trạng thái phải cùng một
//! dạng để so sánh/sắp xếp kiểu chữ (lexicographic) luôn đúng. Quy ước chuẩn:
//! UTC, độ chính xác microgiây, hậu tố `Z` — ví dụ `2026-12-26T11:00:00.123456Z`.
//! Trước khi gom về đây, codebase trộn hai dạng (`Z` và `+00:00`) tuỳ chỗ gọi,
//! khiến so sánh chéo bảng dạng text có thể lệch thứ tự tại ranh giới giây.

use chrono::{DateTime, SecondsFormat, Utc};

/// Thời điểm hiện tại dạng RFC3339 UTC (microgiây, hậu tố `Z`).
#[must_use]
pub fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true)
}

/// Định dạng một mốc thời gian theo cùng quy ước [`now_rfc3339`].
#[must_use]
pub fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Micros, true)
}

/// Ngày hôm nay theo UTC dạng `YYYY-MM-DD` — ranh giới ngày chi tiêu
/// (ngân sách token, usage history).
#[must_use]
pub fn today_utc() -> String {
    Utc::now().format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use chrono::{DateTime, TimeZone, Utc};

    #[test]
    fn now_format_uses_z_suffix_and_micros() {
        let now = super::now_rfc3339();
        assert!(now.ends_with('Z'), "{now}");
        assert!(now.contains('.'), "phải có phần lẻ microgiây: {now}");
        // Parse ngược lại được và đúng là UTC.
        let parsed = DateTime::parse_from_rfc3339(&now).unwrap();
        assert_eq!(parsed.offset().local_minus_utc(), 0);
    }

    #[test]
    fn rfc3339_matches_now_convention() {
        let at = Utc.with_ymd_and_hms(2026, 12, 26, 11, 0, 0).unwrap();
        assert_eq!(super::rfc3339(at), "2026-12-26T11:00:00.000000Z");
    }

    #[test]
    fn today_utc_shape() {
        let today = super::today_utc();
        assert_eq!(today.len(), 10, "{today}");
        assert_eq!(today.as_bytes()[4], b'-');
        assert_eq!(today.as_bytes()[7], b'-');
    }
}
