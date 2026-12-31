//! `bean backup` — snapshot nhất quán của `data.dir` thành một file `.tar.gz`.
//!
//! # Vì sao là lệnh của Bean thay vì `cp`
//!
//! PostgreSQL (store duy nhất từ M33) **đang được serve ghi**; copy PGDATA lúc chạy
//! cho bản chụp lẫn nửa vời — đúng lớp lỗi mà restore lúc cần nhất lại hỏng. Vì vậy
//! DB được chụp bằng `pg_dump` (định dạng custom, snapshot do server quản lý) nên
//! bản chụp luôn nhất quán ngay cả khi instance đang phục vụ chat, không cần dừng
//! Bean (crate `bean-backup`, M32).
//!
//! # Phạm vi đóng gói
//!
//! - DB PostgreSQL được chụp bằng `pg_dump` và đóng gói thành entry `bean.pg-dump`.
//!   Thư mục `pg/` (PGDATA thô) **không** vào archive: copy PGDATA lúc server đang
//!   ghi cho bản chụp lẫn nửa vời, và nội dung của nó đã có trong pg_dump.
//! - Mọi file thường cấp một của `data.dir` (`auth.toml`, `llm-state.json`,
//!   `voice-state.json`, `settings-state.json`, `secrets.env`…) — trừ file
//!   khoá (`*.lock`) và `--no-secrets` bỏ `secrets.env` khi gửi backup ra ngoài.
//! - Toàn bộ thư mục con khác (`audit/`, `checkpoints/`, `skills/`…).
//!
//! Quyền file (`0600` cho auth/secrets) được giữ trong tar vì `append_file` lấy
//! metadata thật; restore chỉ cần giải nén vào thư mục mới, restore pg_dump
//! (`pg_restore --clean --if-exists --no-owner --dbname <db> bean.pg-dump`) rồi
//! chạy lại Bean.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use bean_types::Config;
use chrono::Utc;
use flate2::Compression;
use flate2::write::GzEncoder;
use tar::Builder;

/// Tham số của `bean backup`.
#[derive(Debug, Clone)]
pub struct BackupArgs {
    /// File `.tar.gz` đầu ra; `None` → `bean-backup-<timestamp>.tar.gz` ở CWD.
    pub dest: Option<PathBuf>,
    /// Không đóng gói `secrets.env` (backup mang ra khỏi máy).
    pub no_secrets: bool,
}

/// File khoá do tiến trình tạo, vô nghĩa khi restore.
const LOCK_SUFFIX: &str = ".lock";
use bean_types::config::SECRETS_FILE;
/// Thư mục PGDATA của cluster riêng (M32) — không vào tar (xem mô-đun doc).
const PG_DIR: &str = "pg";
/// Tên entry chứa pg_dump của PostgreSQL trong archive.
const PG_DUMP_ENTRY: &str = "bean.pg-dump";

/// Chạy lệnh `backup` (agents.md mục 18 — vận hành).
///
/// # Errors
/// Lỗi khi nạp cấu hình, resolve URL PostgreSQL, chụp pg_dump hay ghi tar.gz.
pub async fn run(args: &BackupArgs, config_path: Option<&Path>) -> Result<()> {
    let config = Config::load_or_default(config_path).context("nạp cấu hình thất bại")?;
    let data_dir = crate::runtime::expand_tilde(&config.data.dir);
    if !data_dir.is_dir() {
        bail!("data.dir không tồn tại: {}", data_dir.display());
    }
    let dest = args.dest.clone().unwrap_or_else(default_dest);

    // pg_dump nhất quán qua snapshot do server quản lý, chạy được khi Bean đang serve.
    // URL không resolve được là lỗi tường minh — store duy nhất (M33) là PostgreSQL.
    let snapshot = crate::runtime::secret_snapshot(&crate::runtime::secret_store(&config));
    let get_secret = bean_settings::env_first_lookup(snapshot.as_ref());
    let url_env = config.data.postgres_url_env.clone();
    let pg_url = get_secret(&url_env).filter(|value| !value.trim().is_empty());
    let Some(pg_url) = pg_url else {
        bail!("chưa cấu hình URL PostgreSQL qua {url_env} — không có gì để backup");
    };

    let dump_path = std::env::temp_dir().join(format!(
        "bean-pg-dump-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    bean_backup::backup_database(&pg_url, &dump_path.to_string_lossy())
        .await
        .map_err(|error| anyhow::anyhow!(error.to_string()))
        .context("pg_dump PostgreSQL thất bại")?;

    let result = create_backup(&data_dir, &dest, !args.no_secrets, Some(&dump_path))
        .with_context(|| format!("backup vào {}", dest.display()));
    let _ = fs::remove_file(&dump_path);
    result?;
    println!(
        "Đã backup {} → {} ({} byte, kèm PostgreSQL).",
        data_dir.display(),
        dest.display(),
        fs::metadata(&dest).map_or(0, |m| m.len()),
    );
    Ok(())
}

/// Tạo backup: pg_dump đã chụp trước đó + đóng gói phần còn lại của `data.dir`.
///
/// `include_secrets = false` bỏ `secrets.env` — dùng khi archive đi ra ngoài máy.
/// `pg_dump_path` là file pg_dump định dạng custom đã chụp trước đó, đóng gói thành
/// entry [`PG_DUMP_ENTRY`] rồi tự xoá file tạm.
fn create_backup(
    data_dir: &Path,
    dest: &Path,
    include_secrets: bool,
    pg_dump_path: Option<&Path>,
) -> Result<()> {
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).with_context(|| format!("tạo {}", parent.display()))?;
    }

    (|| {
        let output = fs::File::create(dest).with_context(|| format!("tạo {}", dest.display()))?;
        let encoder = GzEncoder::new(output, Compression::default());
        let mut tar = Builder::new(encoder);

        // `append_file` giữ nguyên metadata (HeaderMode::Complete) nên quyền
        // `0600` của auth/secrets sống sót qua tar.
        if let Some(dump_path) = pg_dump_path {
            let mut dump = fs::File::open(dump_path).with_context(|| "mở pg_dump tạm")?;
            tar.append_file(PG_DUMP_ENTRY, &mut dump)
                .with_context(|| format!("đóng gói {PG_DUMP_ENTRY}"))?;
        }

        for entry in
            fs::read_dir(data_dir).with_context(|| format!("đọc {}", data_dir.display()))?
        {
            let entry = entry.context("đọc entry data.dir")?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            let file_type = entry
                .file_type()
                .with_context(|| format!("đọc loại {}", name))?;

            if file_type.is_dir() {
                if name == PG_DIR {
                    // PGDATA thô bỏ qua: pg_dump đã chứa dữ liệu; copy lúc server
                    // ghi là bản chụp hỏng và phình archive không cần thiết.
                    continue;
                }
                tar.append_dir_all(&name, &path)
                    .with_context(|| format!("đóng gói thư mục {name}"))?;
                continue;
            }
            if name.ends_with(LOCK_SUFFIX) || (!include_secrets && name == SECRETS_FILE) {
                continue;
            }
            let mut file = fs::File::open(&path).with_context(|| format!("mở {name}"))?;
            tar.append_file(&name, &mut file)
                .with_context(|| format!("đóng gói {name}"))?;
        }

        let encoder = tar.into_inner().context("chốt archive tar")?;
        encoder
            .finish()
            .context("chốt gzip")?
            .sync_all()
            .context("flush archive")?;
        Ok(())
    })()
}

/// `bean-backup-20261117T033000Z.tar.gz` ở thư mục hiện tại.
fn default_dest() -> PathBuf {
    PathBuf::from(format!(
        "bean-backup-{}.tar.gz",
        Utc::now().format("%Y%m%dT%H%M%SZ")
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::io::Read;

    use super::*;

    /// Dựng `data.dir` giả: auth 0600, audit một file, thư mục con.
    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        fs::create_dir_all(data.join("audit")).unwrap();
        let auth = data.join("auth.toml");
        fs::write(&auth, b"hash = 'x'\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&auth, fs::Permissions::from_mode(0o600)).unwrap();
        }
        fs::write(data.join("audit").join("a.jsonl"), b"{\"tool\":\"x\"}\n").unwrap();
        (temp, data)
    }

    fn read_entry(archive_path: &Path, name: &str) -> Option<Vec<u8>> {
        let file = fs::File::open(archive_path).unwrap();
        let gz = flate2::read::GzDecoder::new(file);
        let mut archive = tar::Archive::new(gz);
        for entry in archive.entries().unwrap() {
            let mut entry = entry.unwrap();
            let path = entry.path().unwrap().to_path_buf();
            if path.to_string_lossy() == name {
                let mut buffer = Vec::new();
                entry.read_to_end(&mut buffer).unwrap();
                return Some(buffer);
            }
        }
        None
    }

    #[test]
    fn backup_includes_auth_audit_and_regular_files() {
        let (temp, data) = fixture();
        let dest = temp.path().join("out").join("backup.tar.gz");
        create_backup(&data, &dest, true, None).unwrap();

        assert_eq!(read_entry(&dest, "auth.toml").unwrap(), b"hash = 'x'\n");
        assert_eq!(
            read_entry(&dest, "audit/a.jsonl").unwrap(),
            b"{\"tool\":\"x\"}\n"
        );
    }

    #[test]
    fn backup_without_secrets_excludes_secret_store() {
        let (temp, data) = fixture();
        fs::write(data.join(SECRETS_FILE), b"KEY=x\n").unwrap();
        let dest = temp.path().join("backup.tar.gz");
        create_backup(&data, &dest, true, None).unwrap();
        assert_eq!(read_entry(&dest, SECRETS_FILE).unwrap(), b"KEY=x\n");

        let dest_no_secrets = temp.path().join("backup-no-secrets.tar.gz");
        create_backup(&data, &dest_no_secrets, false, None).unwrap();
        assert!(read_entry(&dest_no_secrets, SECRETS_FILE).is_none());
        // Phần còn lại vẫn đủ.
        assert!(read_entry(&dest_no_secrets, "auth.toml").is_some());
    }

    #[test]
    fn backup_excludes_pg_directory_and_includes_supplied_dump() {
        let (temp, data) = fixture();
        // PGDATA giả + pg_dump giả (file thường) — chỉ test tầng đóng gói.
        fs::create_dir_all(data.join(PG_DIR).join("base")).unwrap();
        fs::write(data.join(PG_DIR).join("PG_VERSION"), b"18\n").unwrap();
        let dump = temp.path().join("dump.tmp");
        fs::write(&dump, b"PGDMP-fake").unwrap();

        let dest = temp.path().join("backup-pg.tar.gz");
        create_backup(&data, &dest, true, Some(&dump)).unwrap();
        assert!(
            read_entry(&dest, "pg/PG_VERSION").is_none(),
            "PGDATA không vào tar"
        );
        assert_eq!(read_entry(&dest, PG_DUMP_ENTRY).unwrap(), b"PGDMP-fake");
    }

    #[test]
    fn backup_fails_for_missing_data_directory() {
        let temp = tempfile::tempdir().unwrap();
        let missing = temp.path().join("khong-ton-tai");
        let result = create_backup(&missing, &temp.path().join("b.tar.gz"), true, None);
        assert!(
            result.is_err(),
            "data.dir rỗng phải báo lỗi, không tạo archive rác"
        );
    }
}
