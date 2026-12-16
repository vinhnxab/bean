//! Ghi bảng `[[roles]]` và map `agent.user_roles` vào `bean.toml` giữ nguyên định dạng (M38).
//!
//! CRUD role từ UI cần sửa file cấu hình **mà không phá** phần người dùng đã viết tay
//! (comment, thứ tự section, căn lề) — cùng kỹ thuật `toml_edit` với [`super::llm_store`]
//! (G3). Toàn bộ mảng `roles` được ghi đè mỗi lần — danh sách ngắn, và ghi đè toàn mảng
//! đơn giản hơn patch từng entry (không sót entry mồ côi khi xoá). Hệ quả đã được chấp
//! nhận từ G3: comment đứng **bên trong** các entry `[[roles]]` không được giữ khi ghi
//! đè; mọi phần khác của file giữ nguyên byte.
//!
//! Ghi atomic (tmp + rename) và giữ nguyên quyền của file gốc, như
//! [`super::llm_store::write_llm_providers`].

use std::collections::BTreeMap;
use std::path::Path;

use super::agent::RoleConfig;

/// Ghi đè toàn bộ `[[roles]]` của file cấu hình tại `path`.
///
/// File chưa tồn tại ⇒ tạo mới với đúng phần `[[roles]]`. Danh sách rỗng ⇒ xoá luôn
/// mảng `roles` khỏi file thay vì ghi mảng rỗng (RBAC tắt sạch, fail-closed theo
/// `validate_rbac`: mọi `user_roles` còn trỏ vào role nào đó sẽ bị từ chối lúc validate).
///
/// # Errors
/// [`std::io::Error`] khi file tồn tại nhưng không parse được TOML, hoặc không ghi được.
pub fn write_roles(path: &Path, roles: &[RoleConfig]) -> std::io::Result<()> {
    write_doc_with(path, |doc| {
        if roles.is_empty() {
            doc.remove("roles");
            return Ok(());
        }
        doc.insert(
            "roles",
            toml_edit::Item::ArrayOfTables(roles_to_array_of_tables(roles)),
        );
        Ok(())
    })
}

/// Dựng mảng array-of-tables TOML từ danh sách role — dùng chung cho [`write_roles`]
/// (đường ghi trực tiếp) và `bean-settings::SettingsService::set_roles` (đường ghi có
/// validate) để hai nơi không trôi nhau khi thêm trường vào [`RoleConfig`].
#[must_use]
pub fn roles_to_array_of_tables(roles: &[RoleConfig]) -> toml_edit::ArrayOfTables {
    let mut array = toml_edit::ArrayOfTables::new();
    for role in roles {
        array.push(role_to_table(role));
    }
    array
}

/// Ghi lại map `agent.user_roles` — gán identity (`web:admin`, `telegram:<id>`…) vào
/// role từ UI (M38). Map rỗng ⇒ xoá khoá (RBAC tắt: mọi user trong `allowed_users`
/// thấy mọi tool — hành vi một-người-dùng cũ, D10.3).
///
/// # Errors
/// [`std::io::Error`] khi file không parse được TOML hoặc không ghi được.
pub fn write_user_roles(path: &Path, user_roles: &BTreeMap<String, String>) -> std::io::Result<()> {
    write_doc_with(path, |doc| {
        let agent = doc.entry("agent").or_insert(toml_edit::table());
        // `[agent]` viết dạng inline table (`agent = { … }`) thì không chèn được
        // khóa con — thay bằng bảng đầy đủ thay vì panic (như `llm_store`).
        if !agent.is_table() {
            *agent = toml_edit::table();
        }
        let Some(table) = agent.as_table_like_mut() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "`[agent]` không phải bảng TOML",
            ));
        };
        if user_roles.is_empty() {
            table.remove("user_roles");
        } else {
            let mut inline = toml_edit::InlineTable::new();
            for (user, role) in user_roles {
                // `insert` nhận `Value` tường minh (không phải `Into<Value>`).
                inline.insert(user.as_str(), toml_edit::Value::from(role.as_str()));
            }
            table.insert(
                "user_roles",
                toml_edit::Item::Value(toml_edit::Value::InlineTable(inline)),
            );
        }
        Ok(())
    })
}

/// Load `bean.toml` (tạo mới khi chưa có), cho closure sửa doc, rồi ghi atomic giữ
/// quyền file gốc — phần chung của hai hàm ghi phía trên.
fn write_doc_with(
    path: &Path,
    edit: impl FnOnce(&mut toml_edit::DocumentMut) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let mut doc: toml_edit::DocumentMut = raw.parse().map_err(|error| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("file cấu hình không parse được: {error}"),
        )
    })?;
    edit(&mut doc)?;

    let out = doc.to_string();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, out.as_bytes())?;
    // Giữ nguyên quyền của file gốc (thường là 0644); không có metadata cũ
    // (file mới) thì để umask quyết định.
    #[cfg(unix)]
    if let Ok(meta) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Dựng một bảng TOML từ role, bỏ qua trường trống/mặc định — file ghi ra trông như
/// người dùng tự viết tay (một role tối giản chỉ có `name` + `tool_tags`).
fn role_to_table(role: &RoleConfig) -> toml_edit::Table {
    let mut table = toml_edit::Table::new();
    table["name"] = toml_edit::value(role.name.as_str());
    if !role.tool_tags.is_empty() {
        table["tool_tags"] = toml_edit::value(str_array(&role.tool_tags));
    }
    if !role.forbid_tags.is_empty() {
        table["forbid_tags"] = toml_edit::value(str_array(&role.forbid_tags));
    }
    if !role.allowed_tool_tags.is_empty() {
        table["allowed_tool_tags"] = toml_edit::value(str_array(&role.allowed_tool_tags));
    }
    if let Some(budget) = role.context_budget_tokens {
        table["context_budget_tokens"] = toml_edit::value(i64::from(budget));
    }
    if let Some(budget) = role.daily_token_budget {
        table["daily_token_budget"] = toml_edit::value(i64::try_from(budget).unwrap_or(i64::MAX));
    }
    if let Some(provider) = &role.provider {
        table["provider"] = toml_edit::value(provider.as_str());
    }
    if let Some(model) = &role.model {
        table["model"] = toml_edit::value(model.as_str());
    }
    table
}

fn str_array(values: &[String]) -> toml_edit::Array {
    let mut array = toml_edit::Array::new();
    for value in values {
        array.push(value.as_str());
    }
    array
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn role(name: &str, tags: &[&str]) -> RoleConfig {
        RoleConfig {
            name: name.to_string(),
            tool_tags: tags.iter().map(|tag| (*tag).to_string()).collect(),
            forbid_tags: Vec::new(),
            allowed_tool_tags: Vec::new(),
            context_budget_tokens: None,
            daily_token_budget: None,
            provider: None,
            model: None,
        }
    }

    #[test]
    fn write_roles_keeps_other_sections_and_comments() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bean.toml");
        std::fs::write(
            &path,
            "[agent]\nworkspace = \"./w\" # giữ comment này\n\n# M23 — vai trò trực trật\n[[roles]]\nname = \"old\"\n",
        )
        .unwrap();
        write_roles(&path, &[role("qa", &["dev-read"])]).unwrap();
        let out = std::fs::read_to_string(&path).unwrap();
        assert!(
            out.contains("# giữ comment này"),
            "comment [agent] phải giữ: {out}"
        );
        assert!(out.contains("[[roles]]"));
        assert!(out.contains("name = \"qa\""));
        assert!(!out.contains("\"old\""), "role cũ phải bị thay: {out}");
    }

    #[test]
    fn write_roles_empty_removes_section() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bean.toml");
        std::fs::write(&path, "[[roles]]\nname = \"x\"\n[[roles]]\nname = \"y\"\n").unwrap();
        write_roles(&path, &[]).unwrap();
        let out = std::fs::read_to_string(&path).unwrap();
        assert!(!out.contains("roles"), "mảng rỗng phải xoá section: {out}");
    }

    #[test]
    fn write_roles_writes_optional_fields_only_when_set() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bean.toml");
        let mut rich = role("dev", &["dev-write"]);
        rich.context_budget_tokens = Some(50_000);
        write_roles(&path, &[rich]).unwrap();
        let out = std::fs::read_to_string(&path).unwrap();
        assert!(out.contains("context_budget_tokens = 50000"), "{out}");
        assert!(
            !out.contains("forbid_tags"),
            "trường trống không được ghi: {out}"
        );
    }

    #[test]
    fn write_user_roles_roundtrip_and_empty_removes_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bean.toml");
        std::fs::write(&path, "[agent]\nworkspace = \"./w\"\nmax_steps = 25\n").unwrap();
        let mut map = BTreeMap::new();
        map.insert("web:admin".to_string(), "administrator".to_string());
        write_user_roles(&path, &map).unwrap();
        let out = std::fs::read_to_string(&path).unwrap();
        assert!(out.contains("user_roles"), "{out}");
        assert!(
            out.contains("max_steps = 25"),
            "khoá khác của [agent] phải giữ: {out}"
        );
        write_user_roles(&path, &BTreeMap::new()).unwrap();
        let out = std::fs::read_to_string(&path).unwrap();
        assert!(!out.contains("user_roles"), "{out}");
    }
}
