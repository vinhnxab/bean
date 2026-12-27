//! Nguồn thời gian inject được (M47) — mọi mốc timestamp của lõi đều đi qua đây.
//!
//! # Vì sao tách khỏi `scheduler`
//!
//! [`Clock`] sinh ra ở M13 chỉ để scheduler tính `next_run`; từ M47 Router, MCP server
//! auth và learning gate cũng cần "bây giờ" — nhưng phải **inject được** để test expiry,
//! cooldown, retry delay không cần `tokio::sleep`. Trait đặt ở module riêng theo SRP:
//! `scheduler` là worker cron, còn "đồng hồ" là một trách nhiệm chung của lõi.
//!
//! Production dùng [`SystemClock`]; test dùng [`FixedClock`] (`set`/`advance`).

use std::sync::Mutex;
use std::time::Duration;

use chrono::{DateTime, Utc};

/// Nguồn thời gian để test deterministic; production dùng [`SystemClock`].
pub trait Clock: Send + Sync {
    /// Thời điểm UTC hiện tại.
    fn now(&self) -> DateTime<Utc>;
}

/// Clock production, lấy UTC từ hệ điều hành.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// Clock giả có thể đặt/đẩy thời gian trong test.
#[derive(Debug)]
pub struct FixedClock {
    now: Mutex<DateTime<Utc>>,
}

impl FixedClock {
    /// Tạo clock tại một thời điểm UTC cụ thể.
    #[must_use]
    pub fn new(now: DateTime<Utc>) -> Self {
        Self {
            now: Mutex::new(now),
        }
    }

    /// Đặt thời điểm hiện tại.
    pub fn set(&self, now: DateTime<Utc>) {
        match self.now.lock() {
            Ok(mut current) => *current = now,
            Err(poisoned) => *poisoned.into_inner() = now,
        }
    }

    /// Đẩy clock thêm một khoảng thời gian.
    pub fn advance(&self, amount: Duration) {
        let delta = chrono::Duration::from_std(amount).unwrap_or(chrono::Duration::MAX);
        match self.now.lock() {
            Ok(mut current) => *current += delta,
            Err(poisoned) => *poisoned.into_inner() += delta,
        }
    }
}

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        match self.now.lock() {
            Ok(current) => *current,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use chrono::TimeZone;

    use super::{Clock, FixedClock};

    #[test]
    fn fixed_clock_set_and_advance() {
        let start = chrono::Utc
            .with_ymd_and_hms(2026, 12, 27, 10, 0, 0)
            .unwrap();
        let clock = FixedClock::new(start);
        assert_eq!(clock.now(), start);
        clock.advance(std::time::Duration::from_secs(90));
        assert_eq!(clock.now(), start + chrono::Duration::seconds(90));
        clock.set(start);
        assert_eq!(clock.now(), start);
    }
}
