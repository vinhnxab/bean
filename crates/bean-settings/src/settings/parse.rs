use super::types::*;
use crate::SettingsError;
/// Parse chuỗi người dùng nhập thành [`SettingValue`] theo kiểu của khoá.
///
/// # Errors
/// [`SettingsError::InvalidSetting`] khi giá trị không khớp kiểu của khoá.
pub fn parse_value(entry: &SettingEntry, raw: &str) -> Result<SettingValue, SettingsError> {
    let key = entry.path;
    let invalid = |reason: String| SettingsError::InvalidSetting {
        key: key.to_string(),
        reason,
    };
    Ok(match entry.kind {
        SettingKind::Bool => match raw.trim().to_ascii_lowercase().as_str() {
            "true" => SettingValue::Bool(true),
            "false" => SettingValue::Bool(false),
            _ => return Err(invalid("cần `true` hoặc `false`".to_string())),
        },
        SettingKind::U32 => {
            let value: u32 = raw
                .trim()
                .parse()
                .map_err(|_| invalid(format!("cần số nguyên 0..={}", u32::MAX)))?;
            SettingValue::U32(value)
        }
        SettingKind::U64 => {
            const TOML_LIMIT: u64 = i64::MAX as u64;
            let limit = format!("cần số nguyên 0..={TOML_LIMIT} (giới hạn TOML)");
            let value: u64 = raw.trim().parse().map_err(|_| invalid(limit.clone()))?;
            if value > TOML_LIMIT {
                return Err(invalid(limit));
            }
            SettingValue::U64(value)
        }
        SettingKind::F64 => {
            let value: f64 = raw
                .trim()
                .parse()
                .map_err(|_| invalid("cần số thực, ví dụ 1.5".to_string()))?;
            if !value.is_finite() {
                return Err(invalid("phải là số hữu hạn".to_string()));
            }
            SettingValue::F64(value)
        }
        SettingKind::Str => SettingValue::Str(raw.trim().to_string()),
        SettingKind::OptStr => {
            let trimmed = raw.trim();
            SettingValue::OptStr(if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            })
        }
        SettingKind::StrList => SettingValue::StrList(parse_string_list(raw).map_err(invalid)?),
        SettingKind::I64List => SettingValue::I64List(parse_i64_list(raw).map_err(invalid)?),
    })
}

fn parse_string_list(raw: &str) -> Result<Vec<String>, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') {
        return serde_json::from_str::<Vec<String>>(trimmed)
            .map_err(|error| format!("JSON không hợp lệ: {error}"));
    }
    Ok(trimmed
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect())
}

fn parse_i64_list(raw: &str) -> Result<Vec<i64>, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') {
        return serde_json::from_str::<Vec<i64>>(trimmed)
            .map_err(|error| format!("JSON không hợp lệ: {error}"));
    }
    trimmed
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(|item| {
            item.parse::<i64>()
                .map_err(|_| format!("`{item}` không phải số nguyên"))
        })
        .collect()
}
