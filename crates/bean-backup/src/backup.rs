use crate::BackupError;

/// Tham số kết nối đã tách từ URL PostgreSQL.
///
/// Lý do phải parse tay thay vì đưa nguyên URL cho `pg_dump`: các bản pg_dump cũ
/// không nhận `--dbname=URL` đầy đủ trên mọi nền tảng, và Bean cần truyền đúng
/// `--port` (cluster riêng của Bean chạy ở 5434 — bỏ sót là pg_dump nối 5432
/// hệ thống và thất bại với lỗi khó hiểu).
struct PgTarget {
    host: String,
    port: String,
    username: String,
    password: String,
    dbname: String,
}

/// Tách URL `postgresql://user:password@host:port/dbname?params`.
///
/// Chỉ decode các ký tự `%xx` của mật khẩu (URL-encoding chuẩn trong URL); host
/// và dbname giữ nguyên. Không bao giờ log lại kết quả — có chứa mật khẩu.
fn parse_target(database_url: &str) -> Result<PgTarget, BackupError> {
    fn percent_decode(input: &str) -> String {
        let mut out = Vec::with_capacity(input.len());
        let bytes = input.as_bytes();
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'%'
                && index + 2 < bytes.len()
                && let Ok(value) = u8::from_str_radix(&input[index + 1..index + 3], 16)
            {
                out.push(value);
                index += 3;
            } else {
                out.push(bytes[index]);
                index += 1;
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    let rest = database_url
        .strip_prefix("postgresql://")
        .or_else(|| database_url.strip_prefix("postgres://"))
        .ok_or_else(|| {
            BackupError::BackupFailed(format!(
                "URL PostgreSQL không hợp lệ (phải bắt đầu bằng postgresql://): {database_url}"
            ))
        })?;

    // Cắt query string trước — dbname không bao gồm ?sslmode=...
    let rest = rest.split('?').next().unwrap_or(rest);
    // user:password@host:port/dbname
    let (credentials, host_part) = rest.split_once('@').ok_or_else(|| {
        BackupError::BackupFailed("URL PostgreSQL thiếu phần user@host".to_string())
    })?;
    let (username, password) = credentials.split_once(':').unwrap_or((credentials, ""));
    let (host_port, dbname) = host_part.split_once('/').ok_or_else(|| {
        BackupError::BackupFailed("URL PostgreSQL thiếu tên database sau dấu '/'".to_string())
    })?;
    let (host, port) = if host_port.starts_with('[') {
        // IPv6 literal [::1]:5434
        let close = host_port
            .find(']')
            .ok_or_else(|| BackupError::BackupFailed("URL IPv6 thiếu ']'".to_string()))?;
        let host = &host_port[..=close];
        let port = host_port[close + 1..].strip_prefix(':').unwrap_or("5432");
        (host.to_string(), port.to_string())
    } else {
        match host_port.split_once(':') {
            Some((host, port)) => (host.to_string(), port.to_string()),
            None => (host_port.to_string(), "5432".to_string()),
        }
    };
    if username.is_empty() || dbname.is_empty() {
        return Err(BackupError::BackupFailed(
            "URL PostgreSQL thiếu username hoặc dbname".to_string(),
        ));
    }
    Ok(PgTarget {
        host,
        port,
        username: username.to_string(),
        password: percent_decode(password),
        dbname: dbname.to_string(),
    })
}

/// Backup PostgreSQL database using pg_dump
pub async fn backup_to_file(database_url: &str, output_path: &str) -> Result<(), BackupError> {
    // M32: pg_dump CLI (định dạng custom cho pg_restore). Chạy bằng
    // `tokio::process` — `std::process` chặn runtime async trong lúc pg_dump dồn DB.
    let target = parse_target(database_url)?;

    let output = tokio::process::Command::new("pg_dump")
        .arg("--format=custom")
        .arg(format!("--file={output_path}"))
        .arg(format!("--host={}", target.host))
        .arg(format!("--port={}", target.port))
        .arg(format!("--username={}", target.username))
        .arg("--no-owner")
        .env("PGPASSWORD", target.password)
        .arg(&target.dbname)
        .output()
        .await
        .map_err(|e| {
            BackupError::BackupFailed(format!(
                "không chạy được pg_dump (cần cài postgresql-client): {e}"
            ))
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // stderr của pg_dump không chứa mật khẩu (chỉ tên host/db/role) — in được.
        return Err(BackupError::BackupFailed(format!(
            "pg_dump thất bại (mã {:?}): {}",
            output.status.code(),
            stderr.trim()
        )));
    }

    Ok(())
}

/// Restore PostgreSQL database from backup
pub async fn restore_from_file(database_url: &str, backup_path: &str) -> Result<(), BackupError> {
    let target = parse_target(database_url)?;

    let output = tokio::process::Command::new("pg_restore")
        .arg("--clean")
        .arg("--if-exists")
        .arg("--no-owner")
        .arg(format!("--host={}", target.host))
        .arg(format!("--port={}", target.port))
        .arg(format!("--username={}", target.username))
        .env("PGPASSWORD", target.password)
        .arg("--dbname")
        .arg(&target.dbname)
        .arg(backup_path)
        .output()
        .await
        .map_err(|e| {
            BackupError::RestoreFailed(format!(
                "không chạy được pg_restore (cần cài postgresql-client): {e}"
            ))
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(BackupError::RestoreFailed(format!(
            "pg_restore thất bại (mã {:?}): {}",
            output.status.code(),
            stderr.trim()
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    #[test]
    fn parse_target_day_du_host_port_va_mat_khau() {
        let target = parse_target("postgresql://bean:mat%40khau@127.0.0.1:5434/bean").unwrap();
        assert_eq!(target.host, "127.0.0.1");
        assert_eq!(target.port, "5434");
        assert_eq!(target.username, "bean");
        assert_eq!(target.password, "mat@khau");
        assert_eq!(target.dbname, "bean");
    }

    #[test]
    fn parse_target_bo_qua_query_string_va_port_mac_dinh() {
        let target =
            parse_target("postgresql://bean:pw@localhost/bean_test?sslmode=disable").unwrap();
        assert_eq!(target.host, "localhost");
        assert_eq!(target.port, "5432");
        assert_eq!(target.dbname, "bean_test");
    }

    #[test]
    fn parse_target_ipv6_va_url_sai_bao_loi_ro_rang() {
        let target = parse_target("postgresql://bean:pw@[::1]:5434/bean").unwrap();
        assert_eq!(target.host, "[::1]");
        assert_eq!(target.port, "5434");

        assert!(parse_target("mysql://x/y").is_err());
        assert!(parse_target("postgresql://@host/db").is_err());
        assert!(parse_target("postgresql://user:pw@host").is_err());
    }
}
