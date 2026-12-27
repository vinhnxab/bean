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

/// Ngày hôm nay theo múi giờ người dùng (`agent.timezone`) dạng `YYYY-MM-DD`.
///
/// Ranh giới "một ngày" của ngân sách token, lịch sử usage và nhắc việc phải là
/// ngày **của người dùng**, không phải UTC — nếu không hạn mức reset lúc 07:00
/// sáng giờ Việt Nam. Múi giờ lạ/không parse được ⇒ warn + rơi về UTC
/// (fail-open: sai múi giờ không được phép chặn chạy).
#[must_use]
pub fn today_in(timezone: &str) -> String {
    match timezone.parse::<chrono_tz::Tz>() {
        Ok(tz) => Utc::now().with_timezone(&tz).format("%Y-%m-%d").to_string(),
        Err(_) => {
            tracing::warn!(timezone, "múi giờ không hợp lệ — ngày chi tiêu theo UTC");
            today_utc()
        }
    }
}

/// Như [`today_in`] nhưng trả [`chrono::NaiveDate`] — cho closure `today` của
/// finance/CRM reminders (hạn hóa đơn/công nợ là ngày của người dùng).
#[must_use]
pub fn today_date_in(timezone: &str) -> chrono::NaiveDate {
    match timezone.parse::<chrono_tz::Tz>() {
        Ok(tz) => Utc::now().with_timezone(&tz).date_naive(),
        Err(_) => {
            tracing::warn!(timezone, "múi giờ không hợp lệ — ngày nhắc việc theo UTC");
            Utc::now().date_naive()
        }
    }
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

    #[test]
    fn today_in_valid_timezone_has_date_shape() {
        let today = super::today_in("Asia/Ho_Chi_Minh");
        assert_eq!(today.len(), 10, "{today}");
        assert_eq!(today.as_bytes()[4], b'-');
        assert_eq!(today.as_bytes()[7], b'-');
        assert_eq!(super::today_date_in("Asia/Ho_Chi_Minh").to_string(), today);
    }

    #[test]
    fn today_in_invalid_timezone_falls_back_to_utc() {
        // Không được panic, phải trả cùng shape với today_utc (giá trị có thể lệch
        // nhau khi ranh giới ngày — chỉ kiểm tra format).
        let today = super::today_in("Khong-Phai-Mui-Gio");
        assert_eq!(today.len(), 10, "{today}");
        assert_eq!(super::today_date_in("/rug/gio").to_string(), today);
    }
}
