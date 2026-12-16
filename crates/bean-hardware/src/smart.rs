//! S.M.A.R.T. qua `smartctl -j` — NẾU có binary và chạy được.
//!
//! `smartctl` thường cần root/`CAP_SYS_RAWIO`: thiếu quyền ⇒ `unavailable`
//! kèm lý do (phương án đã chốt cho câu hỏi mở mục 8.1 — README hướng dẫn
//! cấp quyền hẹp tuỳ chọn, không bắt buộc). Output JSON parse như dữ liệu
//! không tin cậy; chỉ whitelist trường, serial rút gọn 4 ký tự cuối.

use tokio_util::sync::CancellationToken;

use crate::external::{self, SMART_TIMEOUT};
use crate::types::{SmartDisk, SmartStatus, sanitize_ident, sanitize_label};

/// Trần số ổ quét (máy cá nhân).
const MAX_DISKS: usize = 8;

/// Đo SMART cho mọi ổ `smartctl --scan --json` tìm thấy.
pub async fn collect(cancel: &CancellationToken) -> SmartStatus {
    let scan = external::run_argv(&["smartctl", "--scan", "--json"], SMART_TIMEOUT, cancel).await;
    if let Some(reason) = scan.unavailable_reason("smartctl") {
        return SmartStatus {
            available: false,
            reason: Some(reason),
            disks: Vec::new(),
        };
    }
    let devices = parse_scan_json(&scan.stdout);
    if devices.is_empty() {
        return SmartStatus {
            available: false,
            reason: Some("smartctl không tìm thấy ổ nào".to_owned()),
            disks: Vec::new(),
        };
    }

    let mut disks = Vec::new();
    let mut parsed_any = false;
    for device_path in devices.iter().take(MAX_DISKS) {
        let query = external::run_argv(
            &["smartctl", "-j", device_path.as_str()],
            SMART_TIMEOUT,
            cancel,
        )
        .await;
        if query.cancelled || query.timed_out {
            continue;
        }
        if let Some(disk) = parse_device_json(&query.stdout) {
            parsed_any = true;
            disks.push(disk);
        }
    }
    if !parsed_any {
        return SmartStatus {
            available: false,
            reason: Some(
                "smartctl không đọc được ổ nào — thiếu quyền (root/CAP_SYS_RAWIO) hoặc ổ không hỗ trợ"
                    .to_owned(),
            ),
            disks: Vec::new(),
        };
    }
    disks.sort_by(|a, b| a.device.cmp(&b.device));
    SmartStatus {
        available: true,
        reason: None,
        disks,
    }
}

/// Parse `smartctl --scan --json`: `{"devices":[{"name":"/dev/sda",...}]}`.
#[must_use]
pub fn parse_scan_json(text: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    value
        .get("devices")
        .and_then(serde_json::Value::as_array)
        .map(|devices| {
            devices
                .iter()
                .filter_map(|device| device.get("name").and_then(serde_json::Value::as_str))
                .filter(|name| name.starts_with("/dev/"))
                .map(|name| sanitize_ident(name, 64))
                .filter(|name| !name.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Parse `smartctl -j <dev>` của một ổ. `None` khi JSON không đọc được.
#[must_use]
pub fn parse_device_json(text: &str) -> Option<SmartDisk> {
    let value = serde_json::from_str::<serde_json::Value>(text).ok()?;
    let device = value
        .pointer("/device/name")
        .and_then(serde_json::Value::as_str)
        .map(|name| sanitize_ident(name.rsplit('/').next().unwrap_or_default(), 32))
        .filter(|name| !name.is_empty())?;
    let model = value
        .get("model_name")
        .and_then(serde_json::Value::as_str)
        .map(|model| sanitize_label(model, 64))
        .filter(|model| !model.is_empty());
    let serial_short = value
        .get("serial_number")
        .and_then(serde_json::Value::as_str)
        .map(|serial| {
            let clean: String = serial
                .chars()
                .filter(|character| character.is_ascii_alphanumeric())
                .collect();
            let short: String = clean.chars().rev().take(4).collect();
            short.chars().rev().collect::<String>()
        })
        .filter(|serial| !serial.is_empty());
    let passed = value
        .pointer("/smart_status/passed")
        .and_then(serde_json::Value::as_bool);
    Some(SmartDisk {
        device,
        model,
        serial_short,
        passed,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn scan_json_lists_devices_only_under_dev() {
        let text = r#"{"devices":[{"name":"/dev/sda","type":"sat"},{"name":"wierd"},{"name":"/dev/nvme0"}],"argv":"x"}"#;
        let devices = parse_scan_json(text);
        assert_eq!(devices, vec!["/dev/sda", "/dev/nvme0"]);
        assert!(parse_scan_json("không phải json").is_empty());
        assert!(parse_scan_json("{}").is_empty());
        assert!(parse_scan_json(r#"{"devices":[{"name":"../../etc"}]}"#).is_empty());
    }

    #[test]
    fn device_json_whitelists_fields_and_shortens_serial() {
        let text = r#"{"device":{"name":"/dev/sda","type":"sat"},"model_name":"WDC WD40EFRX-68N32N0","serial_number":"WD-WCC4E1234567","smart_status":{"passed":true}}"#;
        let disk = parse_device_json(text).unwrap();
        assert_eq!(disk.device, "sda");
        assert_eq!(disk.model.as_deref(), Some("WDC WD40EFRX-68N32N0"));
        assert_eq!(disk.serial_short.as_deref(), Some("4567"));
        assert_eq!(disk.passed, Some(true));
    }

    #[test]
    fn device_json_without_smart_status_still_keeps_identity() {
        let text = r#"{"device":{"name":"/dev/sdb"},"model_name":"Samsung SSD","serial_number":"S6PXNS0R"}"#;
        let disk = parse_device_json(text).unwrap();
        assert_eq!(disk.passed, None);
        assert_eq!(disk.serial_short.as_deref(), Some("NS0R"));
        assert!(parse_device_json("rác").is_none());
        assert!(parse_device_json("{}").is_none());
    }

    #[test]
    fn serial_with_weird_chars_is_stripped() {
        let text = r#"{"device":{"name":"/dev/sdc"},"serial_number":"AB-CD`12;rm","smart_status":{"passed":false}}"#;
        let disk = parse_device_json(text).unwrap();
        assert_eq!(disk.serial_short.as_deref(), Some("12rm"));
        assert_eq!(disk.passed, Some(false));
    }
}
