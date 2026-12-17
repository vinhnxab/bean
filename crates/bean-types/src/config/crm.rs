//! Cấu hình `[crm]` — domain CRM giai đoạn 1 (M43, D40).
//!
//! Tool và REST của CRM không cần cấu hình: visibility đi qua RBAC tag
//! `crm-read`/`crm-write`, nhóm tool `crm` trong `[tools].enabled`. Section
//! này chỉ chứa tuỳ chọn **nhắc follow-up khách hàng**.

use serde::{Deserialize, Serialize};

/// Cấu hình nhắc follow-up — pattern `[finance.reminders]`: **tắt là mặc
/// định**, `channel`/`chat_id` rỗng ⇒ không task nền, không thông báo nào
/// (fail-closed).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct CrmRemindersConfig {
    /// Kênh nhận nhắc (`telegram` | kênh web). Rỗng ⇒ tắt; phải đi cùng `chat_id`.
    pub channel: String,
    /// `chat_id` của kênh nhắc. Rỗng ⇒ tắt.
    pub chat_id: String,
    /// Nhắc các follow-up có `next_action_date` đến hạn trong N ngày tới.
    pub days_ahead: u32,
}

impl CrmRemindersConfig {
    /// Bật khi đủ CẢ `channel` và `chat_id` — nửa vời coi như tắt.
    #[must_use]
    pub fn enabled(&self) -> bool {
        !self.channel.is_empty() && !self.chat_id.is_empty()
    }
}

/// Cấu hình `[crm]` — CRM giai đoạn 1.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct CrmConfig {
    /// Nhắc follow-up khách hàng qua kênh chính (mặc định tắt).
    pub reminders: CrmRemindersConfig,
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn empty_is_disabled() {
        let cfg = CrmRemindersConfig::default();
        assert!(!cfg.enabled());
    }

    #[test]
    fn half_filled_is_disabled() {
        let cfg = CrmRemindersConfig {
            channel: "web".to_string(),
            chat_id: String::new(),
            days_ahead: 3,
        };
        assert!(!cfg.enabled());
    }

    #[test]
    fn both_filled_is_enabled() {
        let cfg = CrmRemindersConfig {
            channel: "web".to_string(),
            chat_id: "web:admin".to_string(),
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
days_ahead = 2
"#;
        let cfg: CrmConfig = toml::from_str(raw).expect("parse [crm]");
        assert!(cfg.reminders.enabled());
        assert_eq!(cfg.reminders.days_ahead, 2);
    }
}
