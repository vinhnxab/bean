//! Đồng hồ inject cho sampler và máy trạng thái cảnh báo (DIP).
//!
//! `bean-hardware` không phụ thuộc `bean-core` (nơi trait `Clock` của scheduler
//! sống) nên định nghĩa trait hẹp riêng, đúng vai trò ISP: chỉ `now()`.

use chrono::{DateTime, Utc};

/// Nguồn thời gian cho sampler + đánh giá rule cảnh báo.
pub trait HardwareClock: Send + Sync {
    /// Thời điểm hiện tại (UTC).
    fn now(&self) -> DateTime<Utc>;
}

/// Đồng hồ thật.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl HardwareClock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// Đồng hồ cố định cho test — tăng thủ công bằng [`Self::advance`].
#[derive(Debug)]
pub struct FixedClock(std::sync::Mutex<DateTime<Utc>>);

impl FixedClock {
    /// Đồng hồ đứng ở `start`.
    #[must_use]
    pub fn at(start: DateTime<Utc>) -> Self {
        Self(std::sync::Mutex::new(start))
    }

    /// Tăng thời gian (chỉ dùng trong test).
    pub fn advance(&self, seconds: i64) {
        if let Ok(mut guard) = self.0.lock() {
            *guard += chrono::Duration::seconds(seconds);
        }
    }
}

impl HardwareClock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0.lock().map(|guard| *guard).unwrap_or_default()
    }
}
