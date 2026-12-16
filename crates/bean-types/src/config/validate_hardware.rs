//! Kiểm tra cấu hình `[hardware]` (M39).
//!
//! Chặn ở tầng config những tổ hợp vô nghĩa (đúng nguyên tắc `validate_billing` /
//! `validate_streamer`): lỗi phát hiện lúc gọi tool chỉ cho thông báo mờ nhạt mà model
//! không tự sửa được. Bao gồm cả rule cảnh báo — sai ngưỡng/metric/scope bị từ chối
//! toàn file (fail-closed, không bỏ qua rule lỗi).

use super::error::invalid;
use super::*;

impl Config {
    /// Kiểm tra `[hardware]` (M39).
    pub(super) fn validate_hardware(&self) -> Result<(), ConfigError> {
        let hardware = &self.hardware;
        let interval = u64::from(hardware.sample_interval_seconds);
        if !(u64::from(MIN_SAMPLE_INTERVAL_SECONDS)..=u64::from(MAX_SAMPLE_INTERVAL_SECONDS))
            .contains(&interval)
        {
            return Err(invalid(format!(
                "[hardware].sample_interval_seconds = {} ngoài khoảng cho phép \
                 {MIN_SAMPLE_INTERVAL_SECONDS}..={MAX_SAMPLE_INTERVAL_SECONDS}",
                hardware.sample_interval_seconds
            )));
        }
        let retention = u64::from(hardware.retention_hours);
        if !(u64::from(MIN_RETENTION_HOURS)..=u64::from(MAX_RETENTION_HOURS)).contains(&retention) {
            return Err(invalid(format!(
                "[hardware].retention_hours = {} ngoài khoảng cho phép \
                 {MIN_RETENTION_HOURS}..={MAX_RETENTION_HOURS} (tối thiểu 7 ngày)",
                hardware.retention_hours
            )));
        }
        for mount in &hardware.disk_mounts {
            let mount = mount.trim();
            if mount.is_empty() {
                return Err(invalid(
                    "[hardware].disk_mounts chứa phần tử rỗng — khai mount thật (ví dụ \"/\") \
                     hoặc để mảng rỗng để tự phát hiện",
                ));
            }
            if !mount.starts_with('/') {
                return Err(invalid(format!(
                    "[hardware].disk_mounts = \"{mount}\" không phải mount point tuyệt đối"
                )));
            }
            if mount.chars().any(|c| c.is_whitespace() || c.is_control()) || mount.contains("..") {
                return Err(invalid(format!(
                    "[hardware].disk_mounts = \"{mount}\" chứa ký tự không hợp lệ"
                )));
            }
        }
        self.validate_hardware_alerts()
    }

    /// Kiểm tra `[hardware.alerts]` — rule sai bị từ chối toàn bộ, không nuốt.
    pub(super) fn validate_hardware_alerts(&self) -> Result<(), ConfigError> {
        let alerts = &self.hardware.alerts;
        if alerts.rules.is_empty() {
            // Không rule = không cảnh báo; vẫn yêu cầu channel/chat đi cùng nhau nếu
            // ai đó khai trước — tránh cấu hình "nửa vời" phát hiện sau này.
            let has_channel = !alerts.alert_channel.trim().is_empty();
            let has_chat = !alerts.alert_chat_id.trim().is_empty();
            if has_channel != has_chat {
                return Err(invalid(
                    "[hardware.alerts].alert_channel và alert_chat_id phải khai báo cùng nhau \
                     (hoặc cả hai để trống = không gửi cảnh báo)",
                ));
            }
            return Ok(());
        }
        if !self.hardware.enabled {
            return Err(invalid(
                "[hardware.alerts].rules khai báo nhưng [hardware].enabled = false — \
                 bật [hardware] trước, alerts không thể chạy độc lập",
            ));
        }
        let has_channel = !alerts.alert_channel.trim().is_empty();
        let has_chat = !alerts.alert_chat_id.trim().is_empty();
        if !has_channel || !has_chat {
            return Err(invalid(
                "[hardware.alerts].alert_channel và alert_chat_id bắt buộc khi có rule — \
                 cảnh báo cần đường gửi đã khai báo, không đoán kênh",
            ));
        }
        let mut seen_keys = Vec::new();
        for rule in &alerts.rules {
            let (min, max) = rule.metric.threshold_range();
            if !rule.threshold.is_finite() || !(min..=max).contains(&rule.threshold) {
                return Err(invalid(format!(
                    "[[hardware.alerts.rules]] metric = `{}` threshold = {} ngoài khoảng \
                     hợp lý {min}..={max}",
                    rule.metric.as_str(),
                    rule.threshold
                )));
            }
            if rule.for_seconds == 0 || rule.for_seconds > 86_400 {
                return Err(invalid(format!(
                    "[[hardware.alerts.rules]] metric = `{}` for_seconds = {} ngoài khoảng \
                     1..=86400 (một ngày)",
                    rule.metric.as_str(),
                    rule.for_seconds
                )));
            }
            let key = rule.rule_key();
            if seen_keys.contains(&key) {
                return Err(invalid(format!(
                    "[[hardware.alerts.rules]] rule trùng (`{key}`) — gộp lại thành một rule"
                )));
            }
            seen_keys.push(key);
            if rule.metric.requires_mount() && rule.mount.trim().is_empty() {
                return Err(invalid(format!(
                    "[[hardware.alerts.rules]] metric = `{}` bắt buộc khai `mount` \
                     (ví dụ mount = \"/\")",
                    rule.metric.as_str()
                )));
            }
            if !rule.metric.requires_mount() && !rule.mount.trim().is_empty() {
                return Err(invalid(format!(
                    "[[hardware.alerts.rules]] metric = `{}` không dùng `mount` — chỉ \
                     disk_used_pct/smart_health có scope theo mount",
                    rule.metric.as_str()
                )));
            }
            if rule.metric.requires_service() && rule.service.trim().is_empty() {
                return Err(invalid(format!(
                    "[[hardware.alerts.rules]] metric = `{}` bắt buộc khai `service` \
                     (ví dụ service = \"postgresql\")",
                    rule.metric.as_str()
                )));
            }
            if !rule.metric.requires_service() && !rule.service.trim().is_empty() {
                return Err(invalid(format!(
                    "[[hardware.alerts.rules]] metric = `{}` không dùng `service` — chỉ \
                     service_down có scope theo unit",
                    rule.metric.as_str()
                )));
            }
        }
        Ok(())
    }
}
