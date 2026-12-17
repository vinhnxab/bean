//! Cấu hình `[finance]` — domain kế toán M41.
//!
//! Hiện chỉ chứa tuỳ chọn **nhắc hạn công nợ** (hardening M41, D38.9). Tool
//! và REST của kế toán không cần cấu hình: visibility đi qua RBAC tag
//! `finance-read`/`finance-write`, nhóm tool `finance` trong `[tools].enabled`.

use serde::{Deserialize, Serialize};

/// Cấu hình nhắc hạn công nợ — pattern `[hardware.alerts]`: **tắt là mặc
/// định**, `channel`/`chat_id` rỗng ⇒ không task nền, không thông báo nào
/// (fail-closed).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct FinanceRemindersConfig {
    /// Kênh nhận nhắc (`telegram` | kênh web). Rỗng ⇒ tắt; phải đi cùng `chat_id`.
    pub channel: String,
    /// `chat_id` của kênh nhắc. Rỗng ⇒ tắt.
    pub chat_id: String,
    /// Nhắc trước bao nhiêu ngày so với hạn thanh toán; hóa đơn quá hạn luôn
    /// được nhắc (severity `high`), sắp đến hạn là `medium`.
    pub days_ahead: u32,
}

impl FinanceRemindersConfig {
    /// Bật khi đủ CẢ `channel` và `chat_id` — nửa vời coi như tắt.
    #[must_use]
    pub fn enabled(&self) -> bool {
        !self.channel.is_empty() && !self.chat_id.is_empty()
    }
}

/// Cấu hình `[finance]` — kế toán.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct FinanceConfig {
    /// Nhắc hạn công nợ qua kênh chính (mặc định tắt).
    pub reminders: FinanceRemindersConfig,
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn empty_is_disabled() {
        let cfg = FinanceRemindersConfig::default();
        assert!(!cfg.enabled());
    }

    #[test]
    fn half_filled_is_disabled() {
        let cfg = FinanceRemindersConfig {
            channel: "telegram".to_string(),
            chat_id: String::new(),
            days_ahead: 3,
        };
        assert!(!cfg.enabled());
    }

    #[test]
    fn both_filled_is_enabled() {
        let cfg = FinanceRemindersConfig {
            channel: "telegram".to_string(),
            chat_id: "123".to_string(),
            days_ahead: 3,
        };
        assert!(cfg.enabled());
    }

    #[test]
    fn parses_from_toml() {
        let raw = r#"
[reminders]
channel = "web"
chat_id = "web:admin"
days_ahead = 5
"#;
        let cfg: FinanceConfig = toml::from_str(raw).expect("parse [finance]");
        assert!(cfg.reminders.enabled());
        assert_eq!(cfg.reminders.days_ahead, 5);
    }
}
