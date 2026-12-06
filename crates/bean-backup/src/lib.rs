#![forbid(unsafe_code)]

//! # bean-backup
//!
//! PostgreSQL database backup utilities.
//! M32: Chuyển từ SQLite backup sang PostgreSQL native backup (pg_dump hoặc stream protocol).

pub mod error;
pub mod backup;

pub use error::{BackupError, BackupResult};

/// Backup database to file
pub async fn backup_database(database_url: &str, output_path: &str) -> BackupResult<()> {
    backup::backup_to_file(database_url, output_path).await
}

/// Restore database from file
pub async fn restore_database(database_url: &str, backup_path: &str) -> BackupResult<()> {
    backup::restore_from_file(database_url, backup_path).await
}
