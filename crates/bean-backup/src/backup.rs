use std::process::Command;
use crate::BackupError;

/// Backup PostgreSQL database using pg_dump
pub async fn backup_to_file(database_url: &str, output_path: &str) -> Result<(), BackupError> {
    // M32: sử dụng pg_dump command line tool
    // Yêu cầu PostgreSQL tools được cài đặt trên hệ thống
    
    let output = Command::new("pg_dump")
        .arg("--verbose")
        .arg("--format=custom")
        .arg(format!("--file={}", output_path))
        .env("PGPASSWORD", extract_password(database_url))
        .args(&[
            "--host",
            &extract_host(database_url),
            "--username",
            &extract_username(database_url),
            &extract_dbname(database_url),
        ])
        .output()
        .map_err(|e| BackupError::BackupFailed(format!("pg_dump failed: {}", e)))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(BackupError::BackupFailed(format!("pg_dump error: {}", stderr)));
    }

    Ok(())
}

/// Restore PostgreSQL database from backup
pub async fn restore_from_file(database_url: &str, backup_path: &str) -> Result<(), BackupError> {
    let output = Command::new("pg_restore")
        .arg("--verbose")
        .arg("--clean")
        .arg("--if-exists")
        .arg("--no-owner")
        .arg(backup_path)
        .env("PGPASSWORD", extract_password(database_url))
        .args(&[
            "--host",
            &extract_host(database_url),
            "--username",
            &extract_username(database_url),
            "--dbname",
            &extract_dbname(database_url),
        ])
        .output()
        .map_err(|e| BackupError::RestoreFailed(format!("pg_restore failed: {}", e)))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(BackupError::RestoreFailed(format!("pg_restore error: {}", stderr)));
    }

    Ok(())
}

// Helper functions to parse PostgreSQL connection URL
fn extract_host(database_url: &str) -> String {
    // postgresql://user:password@localhost:5432/dbname
    database_url
        .split('@')
        .nth(1)
        .and_then(|host_part| host_part.split(':').next())
        .unwrap_or("localhost")
        .to_string()
}

fn extract_username(database_url: &str) -> String {
    database_url
        .split("://")
        .nth(1)
        .and_then(|creds| creds.split(':').next())
        .unwrap_or("postgres")
        .to_string()
}

fn extract_password(database_url: &str) -> String {
    database_url
        .split("://")
        .nth(1)
        .and_then(|creds| creds.split(':').nth(1))
        .and_then(|pwd_part| pwd_part.split('@').next())
        .unwrap_or("")
        .to_string()
}

fn extract_dbname(database_url: &str) -> String {
    database_url
        .split('/')
        .last()
        .unwrap_or("bean")
        .to_string()
}
