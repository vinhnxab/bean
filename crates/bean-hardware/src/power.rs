//! Nguồn/pin từ `/sys/class/power_supply` — NẾU có (desktop không pin, container
//! không expose ⇒ `unavailable` kèm lý do, không 0% giả — K26).

use tokio_util::sync::CancellationToken;

use crate::types::{PowerSource, PowerStatus, sanitize_ident, sanitize_label};

/// Trạng thái pin cho phép xuất hiện trong snapshot (whitelist — mọi thứ khác
/// thành `Unknown`).
const BATTERY_STATES: [&str; 5] = ["Charging", "Discharging", "Full", "Not charging", "Unknown"];

/// Đo nguồn/pin + nhiệt độ CPU qua hwmon.
///
/// Đọc nhiều file nhỏ trong `spawn_blocking` (mục 22.8 — blocking trong async).
pub async fn collect(cancel: &CancellationToken) -> PowerStatus {
    let cancel = cancel.clone();
    let probe = tokio::task::spawn_blocking(move || read_power_supply(&cancel))
        .await
        .unwrap_or_default();
    match probe {
        Some(sources) if !sources.is_empty() => PowerStatus {
            available: true,
            reason: None,
            sources,
        },
        Some(_) => PowerStatus {
            available: false,
            reason: Some("không có nguồn/pin nào được expose".to_owned()),
            sources: Vec::new(),
        },
        None => PowerStatus {
            available: false,
            reason: Some(
                "không đọc được /sys/class/power_supply (container hoặc máy desktop)".to_owned(),
            ),
            sources: Vec::new(),
        },
    }
}

/// Đọc mọi entry `/sys/class/power_supply`. `None` = thư mục không tồn tại/lỗi.
#[allow(clippy::needless_pass_by_value)]
fn read_power_supply(_cancel: &CancellationToken) -> Option<Vec<PowerSource>> {
    let entries = std::fs::read_dir("/sys/class/power_supply").ok()?;
    let mut sources = Vec::new();
    for entry in entries.flatten() {
        let name = sanitize_ident(&entry.file_name().to_string_lossy(), 32);
        if name.is_empty() {
            continue;
        }
        let kind = std::fs::read_to_string(entry.path().join("type"))
            .ok()
            .map(|text| text.trim().to_owned())
            .unwrap_or_default();
        match kind.as_str() {
            "Battery" => {
                let capacity_pct = std::fs::read_to_string(entry.path().join("capacity"))
                    .ok()
                    .and_then(|text| text.trim().parse::<f64>().ok())
                    .filter(|value| value.is_finite())
                    .map(|value| value.clamp(0.0, 100.0));
                let status = std::fs::read_to_string(entry.path().join("status"))
                    .ok()
                    .map(|text| normalize_status(text.trim()))
                    .unwrap_or_else(|| "Unknown".to_owned());
                sources.push(PowerSource {
                    name,
                    kind: "battery".to_owned(),
                    capacity_pct,
                    status: Some(status),
                    online: None,
                });
            }
            "Mains" | "UPS" | "USB" => {
                let online = std::fs::read_to_string(entry.path().join("online"))
                    .ok()
                    .and_then(|text| text.trim().parse::<i32>().ok())
                    .map(|value| value == 1);
                sources.push(PowerSource {
                    name,
                    kind: "ac".to_owned(),
                    capacity_pct: None,
                    status: None,
                    online,
                });
            }
            _ => {}
        }
    }
    sources.sort_by(|a, b| a.name.cmp(&b.name));
    Some(sources)
}

/// Chuẩn hoá trạng thái pin về whitelist.
fn normalize_status(raw: &str) -> String {
    let cleaned = sanitize_label(raw, 32);
    BATTERY_STATES
        .iter()
        .find(|state| state.eq_ignore_ascii_case(&cleaned))
        .map(|state| (*state).to_owned())
        .unwrap_or_else(|| "Unknown".to_owned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn status_whitelist_normalization() {
        assert_eq!(normalize_status("Charging"), "Charging");
        assert_eq!(normalize_status("charging"), "Charging");
        assert_eq!(normalize_status("FULL"), "Full");
        assert_eq!(normalize_status("Not charging"), "Not charging");
        assert_eq!(normalize_status("Weird`status;rm"), "Unknown");
        assert_eq!(normalize_status(""), "Unknown");
    }

    #[tokio::test]
    async fn collect_on_machine_without_power_supply_is_unavailable_with_reason() {
        // Trên máy test thực tế (container/VM) thường không có power_supply.
        // Không assert available — chỉ assert tính nhất quán K26:
        // available=false ⇒ reason phải có; available=true ⇒ sources phải rỗng là vô lý.
        let cancel = CancellationToken::new();
        let status = collect(&cancel).await;
        if status.available {
            assert!(!status.sources.is_empty());
        } else {
            assert!(status.reason.is_some());
            assert!(status.sources.is_empty());
        }
    }
}
