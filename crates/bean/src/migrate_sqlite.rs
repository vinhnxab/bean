//! `bean migrate-sqlite` (M32) — chuyển dữ liệu từ SQLite fallback sang PostgreSQL.
//!
//! # Vì sao là lệnh một lần
//!
//! Dual-store giữ SQLite cho headless/e2e/eval, nhưng cài đặt thật của người dùng
//! có thể đã chạy bằng SQLite trước khi bật `[data].postgres_url_env`. Lệnh này
//! chụp **toàn bộ** bảng nghiệp vụ của `data.dir/bean.db` sang PG trong **một
//! transaction**: either xong trọn vẹn, either không đổi gì — không có trạng thái
//! "nửa chừng" giữa hai store.
//!
//! # An toàn
//!
//! - Mặc định **từ chối ghi** khi PG đã có dữ liệu: phải bật `--truncate` một cách
//!   tường minh (mất dữ liệu PG hiện có) để tránh nhân đôi id/khoá chính.
//! - Giữ nguyên id của mọi bảng có sequence, xong thì `setval` về MAX(id)+1 —
//!   các bản ghi mới sau migration không đụng id cũ.
//! - Chỉ in tên biến env và số hàng; **không bao giờ** in URL/khẩu PG.
//! - `--dry-run` chỉ đếm và báo cáo, không mở transaction ghi.

use std::path::Path;

use anyhow::{Context, bail};
use rusqlite::OpenFlags;

/// Tham số của `bean migrate-sqlite`.
#[derive(Debug, Clone, Copy)]
pub struct MigrateSqliteArgs {
    /// Chỉ đếm và báo cáo, không ghi gì vào PostgreSQL.
    pub dry_run: bool,
    /// Xoá sạch bảng PG (`TRUNCATE ... RESTART IDENTITY CASCADE`) trước khi ghi.
    /// Bắt buộc khi PG đã có dữ liệu — tường minh vì hành động phá huỷ.
    pub truncate: bool,
}

/// Các bảng có `BIGSERIAL id` cần `setval` sau khi ghi id tường minh.
const SERIAL_TABLES: [&str; 10] = [
    "sessions",
    "messages",
    "memories",
    "scheduled_tasks",
    "outbox",
    "confirm_log",
    "usage",
    "work_projects",
    "work_tasks",
    "work_notes",
];

/// Toàn bộ bảng cần xoá khi `--truncate` — một câu TRUNCATE để CASCADE đúng
/// thứ tự khoá ngoại (sessions → messages/confirm_log/scheduled_tasks;
/// work_projects → work_tasks → work_notes).
const TRUNCATE_TABLES: [&str; 14] = [
    "messages",
    "confirm_log",
    "scheduled_tasks",
    "sessions",
    "memories",
    "outbox",
    "web_sessions",
    "usage",
    "mcp_clients",
    "tool_overrides",
    "project_tool_allows",
    "push_subscriptions",
    "work_notes",
    "work_projects",
];

/// Chạy lệnh `migrate-sqlite`.
pub async fn run(args: &MigrateSqliteArgs, config_path: Option<&Path>) -> anyhow::Result<()> {
    let config = bean_types::config::Config::load_or_default(config_path)
        .context("nạp cấu hình thất bại")?;
    let data_dir = crate::chat::expand_tilde(&config.data.dir);
    let sqlite_path = data_dir.join("bean.db");
    if !sqlite_path.is_file() {
        bail!(
            "không tìm thấy SQLite {}: không có gì để chuyển",
            sqlite_path.display()
        );
    }

    // Resolve URL PG đúng thứ tự ưu tiên secret chuẩn (env > secrets.env) — cùng
    // logic `open_store`, nhưng in thêm hướng dẫn khi chưa cấu hình.
    let snapshot = crate::chat::secret_snapshot(&crate::chat::secret_store(&config));
    let get_secret = bean_settings::env_first_lookup(snapshot.as_ref());
    let url_env = config.data.postgres_url_env.clone();
    let url = get_secret(&url_env)
        .filter(|value| !value.trim().is_empty())
        .with_context(|| {
            format!(
                "chưa cấu hình PostgreSQL — đặt {url_env} trong secrets.env (bean secret set {url_env}) hoặc biến môi trường"
            )
        })?;

    let pool = bean_db::init_pool(&url).await.with_context(|| {
        format!(
            "không kết nối được PostgreSQL qua {url_env} — kiểm tra cluster (scripts/setup-db.sh)"
        )
    })?;

    // Bảng nào có trong sqlite mới chuyển — DB cũ (trước Bean World/Web Push) có
    // thể thiếu bảng mới, thiếu tức là không có dữ liệu gì phải chuyển.
    let conn =
        rusqlite::Connection::open_with_flags(&sqlite_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("mở {}", sqlite_path.display()))?;
    let existing: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
            .context("đọc sqlite_master")?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .context("đọc sqlite_master")?;
        rows.filter_map(Result::ok).collect()
    };
    let has = |table: &str| existing.iter().any(|name| name == table);

    if args.dry_run {
        println!(
            "dry-run — chỉ đếm, không ghi (nguồn: {})",
            sqlite_path.display()
        );
        for table in TRUNCATE_TABLES {
            if !has(table) {
                println!("  {table:<24} (không có trong sqlite — bỏ qua)");
                continue;
            }
            let count = count_sqlite(&conn, table)?;
            println!("  {table:<24} {count} hàng");
        }
        println!("Chạy lại không có --dry-run để chuyển dữ liệu thực.");
        return Ok(());
    }

    // Chặn nhân đôi: PG đã có dữ liệu mà không có --truncate thì dừng trước khi
    // mở transaction (đề xuất cờ thay vì tự đoán).
    if !args.truncate {
        for table in TRUNCATE_TABLES {
            // Tên bảng đến từ hằng số nội bộ (không phải input người dùng) —
            // QueryBuilder là đường dựng SQL động hợp lệ của sqlx 0.9.
            let count: i64 = sqlx::QueryBuilder::<sqlx::Postgres>::new("SELECT COUNT(*) FROM ")
                .push(table)
                .build_query_scalar()
                .fetch_one(&pool)
                .await
                .with_context(|| format!("đếm hàng {table} trong PostgreSQL"))?;
            if count > 0 {
                bail!(
                    "PostgreSQL đã có {count} hàng trong '{table}' — chạy lại với --truncate để xoá sạch trước khi chuyển (mất dữ liệu PG hiện có)"
                );
            }
        }
    }

    let mut tx = pool
        .begin()
        .await
        .context("mở transaction migration thất bại")?;
    if args.truncate {
        let mut qb = sqlx::QueryBuilder::<sqlx::Postgres>::new("TRUNCATE TABLE ");
        for (index, table) in TRUNCATE_TABLES.iter().enumerate() {
            if index > 0 {
                qb.push(", ");
            }
            qb.push(table);
        }
        qb.push(" RESTART IDENTITY CASCADE");
        qb.build()
            .execute(&mut *tx)
            .await
            .context("TRUNCATE bảng PostgreSQL thất bại")?;
        println!(
            "Đã xoá sạch {} bảng PostgreSQL (--truncate).",
            TRUNCATE_TABLES.len()
        );
    }

    let mut total = 0usize;
    total += migrate_sessions(&conn, &mut tx).await?;
    total += migrate_messages(&conn, &mut tx).await?;
    total += migrate_memories(&conn, &mut tx).await?;
    total += migrate_scheduled_tasks(&conn, &mut tx).await?;
    total += migrate_outbox(&conn, &mut tx).await?;
    total += migrate_web_sessions(&conn, &mut tx).await?;
    total += migrate_usage(&conn, &mut tx).await?;
    total += migrate_mcp_clients(&conn, &mut tx).await?;
    total += migrate_tool_overrides(&conn, &mut tx).await?;
    total += migrate_project_tool_allows(&conn, &mut tx).await?;
    total += migrate_push_subscriptions(&conn, &mut tx).await?;
    total += migrate_confirm_log(&conn, &mut tx).await?;
    total += migrate_work(&conn, &mut tx).await?;

    // Sequence các bảng id tường minh phải nhảy qua MAX(id) — nếu không, bản ghi
    // mới sau migration đụng id cũ và lỗi khoá chính khó hiểu.
    for table in SERIAL_TABLES {
        sqlx::QueryBuilder::<sqlx::Postgres>::new("SELECT setval(pg_get_serial_sequence('")
            .push(table)
            .push("', 'id'), COALESCE((SELECT MAX(id) FROM ")
            .push(table)
            .push("), 0) + 1, false)")
            .build()
            .execute(&mut *tx)
            .await
            .with_context(|| format!("setval sequence của {table}"))?;
    }

    tx.commit().await.context("commit migration thất bại")?;
    println!(
        "Xong: đã chuyển {total} hàng từ {} sang PostgreSQL ({url_env}).",
        sqlite_path.display()
    );
    Ok(())
}

fn count_sqlite(conn: &rusqlite::Connection, table: &str) -> anyhow::Result<usize> {
    let count: i64 = conn
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .with_context(|| format!("đếm bảng {table}"))?;
    Ok(count.max(0) as usize)
}

/// Bảng có trong sqlite? — gọi trước mỗi lần chuyển để DB cũ thiếu bảng mới vẫn chạy.
fn table_exists(conn: &rusqlite::Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |_| Ok(()),
    )
    .is_ok()
}

async fn migrate_sessions(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    if !table_exists(conn, "sessions") {
        return Ok(0);
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, channel, chat_id, user_id, title, archived, summary, created_at, updated_at \
             FROM sessions ORDER BY id",
        )
        .context("prepare sessions")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
            ))
        })
        .context("query sessions")?;
    let mut count = 0usize;
    for row in rows {
        let (id, channel, chat_id, user_id, title, archived, summary, created_at, updated_at) =
            row.context("đọc hàng sessions")?;
        sqlx::query(
            "INSERT INTO sessions (id, channel, chat_id, user_id, title, archived, summary, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(id)
        .bind(&channel)
        .bind(&chat_id)
        .bind(&user_id)
        .bind(&title)
        .bind(archived as i32)
        .bind(&summary)
        .bind(&created_at)
        .bind(&updated_at)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("ghi sessions id={id}"))?;
        count += 1;
    }
    println!("  sessions            {count} hàng");
    Ok(count)
}

async fn migrate_messages(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    if !table_exists(conn, "messages") {
        return Ok(0);
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, session_id, seq, role, content_json, text_for_search, created_at \
             FROM messages ORDER BY id",
        )
        .context("prepare messages")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })
        .context("query messages")?;
    let mut count = 0usize;
    for row in rows {
        let (id, session_id, seq, role, content_json, text_for_search, created_at) =
            row.context("đọc hàng messages")?;
        // TEXT sqlite → JSONB PG: parse bắt lỗi sớm thay vì để JSONB từ chối lúc INSERT.
        let content: serde_json::Value = serde_json::from_str(&content_json)
            .with_context(|| format!("messages id={id}: content_json không phải JSON hợp lệ"))?;
        sqlx::query(
            "INSERT INTO messages (id, session_id, seq, role, content_json, text_for_search, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(session_id)
        .bind(seq)
        .bind(&role)
        .bind(content)
        .bind(&text_for_search)
        .bind(&created_at)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("ghi messages id={id}"))?;
        count += 1;
    }
    println!("  messages            {count} hàng");
    Ok(count)
}

async fn migrate_memories(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    if !table_exists(conn, "memories") {
        return Ok(0);
    }
    let mut stmt = conn
        .prepare("SELECT id, text, tags, created_at FROM memories ORDER BY id")
        .context("prepare memories")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .context("query memories")?;
    let mut count = 0usize;
    for row in rows {
        let (id, text, tags, created_at) = row.context("đọc hàng memories")?;
        sqlx::query("INSERT INTO memories (id, text, tags, created_at) VALUES ($1, $2, $3, $4)")
            .bind(id)
            .bind(&text)
            .bind(&tags)
            .bind(&created_at)
            .execute(&mut **tx)
            .await
            .with_context(|| format!("ghi memories id={id}"))?;
        count += 1;
    }
    println!("  memories            {count} hàng");
    Ok(count)
}

async fn migrate_scheduled_tasks(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    if !table_exists(conn, "scheduled_tasks") {
        return Ok(0);
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, cron, prompt, session_id, channel, chat_id, allowed_tools, next_run, \
                    enabled, created_at, last_run_at, last_status \
             FROM scheduled_tasks ORDER BY id",
        )
        .context("prepare scheduled_tasks")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, Option<String>>(10)?,
                row.get::<_, String>(11)?,
            ))
        })
        .context("query scheduled_tasks")?;
    let mut count = 0usize;
    for row in rows {
        let (
            id,
            cron,
            prompt,
            session_id,
            channel,
            chat_id,
            allowed_tools,
            next_run,
            enabled,
            created_at,
            last_run_at,
            last_status,
        ) = row.context("đọc hàng scheduled_tasks")?;
        let allowed: serde_json::Value = serde_json::from_str(&allowed_tools)
            .with_context(|| format!("scheduled_tasks id={id}: allowed_tools không phải JSON"))?;
        sqlx::query(
            "INSERT INTO scheduled_tasks (id, cron, prompt, session_id, channel, chat_id, \
             allowed_tools, next_run, enabled, created_at, last_run_at, last_status) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(id)
        .bind(&cron)
        .bind(&prompt)
        .bind(session_id)
        .bind(&channel)
        .bind(&chat_id)
        .bind(allowed)
        .bind(&next_run)
        .bind(enabled as i32)
        .bind(&created_at)
        .bind(last_run_at)
        .bind(&last_status)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("ghi scheduled_tasks id={id}"))?;
        count += 1;
    }
    println!("  scheduled_tasks     {count} hàng");
    Ok(count)
}

async fn migrate_outbox(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    if !table_exists(conn, "outbox") {
        return Ok(0);
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, channel, chat_id, payload_json, attempts, next_attempt_at, last_error, created_at \
             FROM outbox ORDER BY id",
        )
        .context("prepare outbox")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })
        .context("query outbox")?;
    let mut count = 0usize;
    for row in rows {
        let (id, channel, chat_id, payload_json, attempts, next_attempt_at, last_error, created_at) =
            row.context("đọc hàng outbox")?;
        let payload: serde_json::Value = serde_json::from_str(&payload_json)
            .with_context(|| format!("outbox id={id}: payload_json không phải JSON"))?;
        sqlx::query(
            "INSERT INTO outbox (id, channel, chat_id, payload_json, attempts, next_attempt_at, last_error, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(id)
        .bind(&channel)
        .bind(&chat_id)
        .bind(payload)
        .bind(attempts as i32)
        .bind(&next_attempt_at)
        .bind(&last_error)
        .bind(&created_at)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("ghi outbox id={id}"))?;
        count += 1;
    }
    println!("  outbox              {count} hàng");
    Ok(count)
}

async fn migrate_web_sessions(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    if !table_exists(conn, "web_sessions") {
        return Ok(0);
    }
    let mut stmt = conn
        .prepare(
            "SELECT token_hash, user_id, created_at, expires_at, last_seen \
             FROM web_sessions",
        )
        .context("prepare web_sessions")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .context("query web_sessions")?;
    let mut count = 0usize;
    for row in rows {
        let (token_hash, user_id, created_at, expires_at, last_seen) =
            row.context("đọc hàng web_sessions")?;
        sqlx::query(
            "INSERT INTO web_sessions (token_hash, user_id, created_at, expires_at, last_seen) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(token_hash) // BLOB sqlite → BYTEA PG
        .bind(&user_id)
        .bind(&created_at)
        .bind(&expires_at)
        .bind(&last_seen)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("ghi web_sessions user={user_id}"))?;
        count += 1;
    }
    println!("  web_sessions        {count} hàng");
    Ok(count)
}

/// `usage` sqlite là 3 bảng (tổng / theo role / theo model) — PG gộp thành 1 bảng
/// với sentinel 'default' (xem postgres/q_usage_web.rs).
async fn migrate_usage(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    let mut count = 0usize;
    if table_exists(conn, "usage") {
        let mut stmt = conn
            .prepare("SELECT day, input_tokens, output_tokens FROM usage")
            .context("prepare usage")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .context("query usage")?;
        for row in rows {
            let (day, input, output) = row.context("đọc hàng usage")?;
            upsert_usage_row(tx, "default", "default", &day, input, output).await?;
            count += 1;
        }
    }
    if table_exists(conn, "usage_by_role") {
        let mut stmt = conn
            .prepare("SELECT day, role, input_tokens, output_tokens FROM usage_by_role")
            .context("prepare usage_by_role")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .context("query usage_by_role")?;
        for row in rows {
            let (day, role, input, output) = row.context("đọc hàng usage_by_role")?;
            upsert_usage_row(tx, &role, "default", &day, input, output).await?;
            count += 1;
        }
    }
    if table_exists(conn, "usage_by_model") {
        let mut stmt = conn
            .prepare("SELECT day, model, input_tokens, output_tokens FROM usage_by_model")
            .context("prepare usage_by_model")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .context("query usage_by_model")?;
        for row in rows {
            let (day, model, input, output) = row.context("đọc hàng usage_by_model")?;
            upsert_usage_row(tx, "default", &model, &day, input, output).await?;
            count += 1;
        }
    }
    println!("  usage               {count} hàng");
    Ok(count)
}

async fn upsert_usage_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    role: &str,
    model: &str,
    day: &str,
    input: i64,
    output: i64,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO usage (user_role, model, input_tokens, output_tokens, created_at) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (user_role, model, created_at) DO UPDATE SET \
           input_tokens = usage.input_tokens + EXCLUDED.input_tokens, \
           output_tokens = usage.output_tokens + EXCLUDED.output_tokens",
    )
    .bind(role)
    .bind(model)
    .bind(input)
    .bind(output)
    .bind(day)
    .execute(&mut **tx)
    .await
    .with_context(|| format!("ghi usage ngày {day} (role={role}, model={model})"))?;
    Ok(())
}

async fn migrate_mcp_clients(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    if !table_exists(conn, "mcp_clients") {
        return Ok(0);
    }
    let mut stmt = conn
        .prepare("SELECT token_hash, name, role, created_at, expires_at FROM mcp_clients")
        .context("prepare mcp_clients")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .context("query mcp_clients")?;
    let mut count = 0usize;
    for row in rows {
        let (token_hash, name, role, created_at, expires_at) =
            row.context("đọc hàng mcp_clients")?;
        sqlx::query(
            "INSERT INTO mcp_clients (token_hash, name, role, created_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(&token_hash)
        .bind(&name)
        .bind(&role)
        .bind(&created_at)
        .bind(&expires_at)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("ghi mcp_clients name={name}"))?;
        count += 1;
    }
    println!("  mcp_clients         {count} hàng");
    Ok(count)
}

async fn migrate_tool_overrides(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    if !table_exists(conn, "tool_overrides") {
        return Ok(0);
    }
    let mut stmt = conn
        .prepare("SELECT name, enabled, updated_at, updated_by FROM tool_overrides")
        .context("prepare tool_overrides")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .context("query tool_overrides")?;
    let mut count = 0usize;
    for row in rows {
        let (name, enabled, updated_at, updated_by) = row.context("đọc hàng tool_overrides")?;
        sqlx::query(
            "INSERT INTO tool_overrides (name, enabled, updated_at, updated_by) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(&name)
        .bind(enabled as i32)
        .bind(&updated_at)
        .bind(&updated_by)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("ghi tool_overrides name={name}"))?;
        count += 1;
    }
    println!("  tool_overrides      {count} hàng");
    Ok(count)
}

async fn migrate_project_tool_allows(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    if !table_exists(conn, "project_tool_allows") {
        return Ok(0);
    }
    let mut stmt = conn
        .prepare("SELECT project, tool, created_at, created_by FROM project_tool_allows")
        .context("prepare project_tool_allows")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })
        .context("query project_tool_allows")?;
    let mut count = 0usize;
    for row in rows {
        let (project, tool, created_at, created_by) =
            row.context("đọc hàng project_tool_allows")?;
        sqlx::query(
            "INSERT INTO project_tool_allows (project, tool, created_at, created_by) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(&project)
        .bind(&tool)
        .bind(&created_at)
        .bind(&created_by)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("ghi project_tool_allows {project}/{tool}"))?;
        count += 1;
    }
    println!("  project_tool_allows {count} hàng");
    Ok(count)
}

async fn migrate_push_subscriptions(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    if !table_exists(conn, "push_subscriptions") {
        return Ok(0);
    }
    let mut stmt = conn
        .prepare(
            "SELECT endpoint, p256dh, auth, user_agent, created_at, failure_count \
             FROM push_subscriptions",
        )
        .context("prepare push_subscriptions")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })
        .context("query push_subscriptions")?;
    let mut count = 0usize;
    for row in rows {
        let (endpoint, p256dh, auth, user_agent, created_at, failure_count) =
            row.context("đọc hàng push_subscriptions")?;
        sqlx::query(
            "INSERT INTO push_subscriptions (endpoint, p256dh, auth, user_agent, created_at, failure_count) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&endpoint)
        .bind(&p256dh)
        .bind(&auth)
        .bind(&user_agent)
        .bind(&created_at)
        .bind(failure_count)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("ghi push_subscriptions endpoint={}", truncate_for_log(&endpoint)))?;
        count += 1;
    }
    println!("  push_subscriptions  {count} hàng");
    Ok(count)
}

async fn migrate_confirm_log(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    if !table_exists(conn, "confirm_log") {
        return Ok(0);
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, session_id, run_id, confirm_id, tool, risk, prompt, outcome, decided_by, role, created_at, resolved_at \
             FROM confirm_log ORDER BY id",
        )
        .context("prepare confirm_log")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, String>(10)?,
                row.get::<_, String>(11)?,
            ))
        })
        .context("query confirm_log")?;
    let mut count = 0usize;
    for row in rows {
        let (
            id,
            session_id,
            run_id,
            confirm_id,
            tool,
            risk,
            prompt,
            outcome,
            decided_by,
            role,
            created_at,
            resolved_at,
        ) = row.context("đọc hàng confirm_log")?;
        sqlx::query(
            "INSERT INTO confirm_log (id, session_id, run_id, confirm_id, tool, risk, prompt, \
             outcome, decided_by, role, created_at, resolved_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(id)
        .bind(session_id)
        .bind(&run_id)
        .bind(&confirm_id)
        .bind(&tool)
        .bind(&risk)
        .bind(&prompt)
        .bind(&outcome)
        .bind(&decided_by)
        .bind(&role)
        .bind(&created_at)
        .bind(&resolved_at)
        .execute(&mut **tx)
        .await
        .with_context(|| format!("ghi confirm_log id={id}"))?;
        count += 1;
    }
    println!("  confirm_log         {count} hàng");
    Ok(count)
}

/// Bean World: work_projects → work_tasks → work_notes (đúng thứ tự khoá ngoại).
async fn migrate_work(
    conn: &rusqlite::Connection,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> anyhow::Result<usize> {
    let mut count = 0usize;
    if table_exists(conn, "work_projects") {
        let mut stmt = conn
            .prepare(
                "SELECT id, name, description, status, created_at, updated_at \
                 FROM work_projects ORDER BY id",
            )
            .context("prepare work_projects")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })
            .context("query work_projects")?;
        for row in rows {
            let (id, name, description, status, created_at, updated_at) =
                row.context("đọc hàng work_projects")?;
            sqlx::query(
                "INSERT INTO work_projects (id, name, description, status, created_at, updated_at) \
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(id)
            .bind(&name)
            .bind(&description)
            .bind(&status)
            .bind(&created_at)
            .bind(&updated_at)
            .execute(&mut **tx)
            .await
            .with_context(|| format!("ghi work_projects id={id}"))?;
            count += 1;
        }
    }
    if table_exists(conn, "work_tasks") {
        let mut stmt = conn
            .prepare(
                "SELECT id, project_id, title, notes, status, priority, assignee, created_by, \
                        created_at, updated_at, done_at \
                 FROM work_tasks ORDER BY id",
            )
            .context("prepare work_tasks")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, String>(9)?,
                    row.get::<_, Option<String>>(10)?,
                ))
            })
            .context("query work_tasks")?;
        for row in rows {
            let (
                id,
                project_id,
                title,
                notes,
                status,
                priority,
                assignee,
                created_by,
                created_at,
                updated_at,
                done_at,
            ) = row.context("đọc hàng work_tasks")?;
            sqlx::query(
                "INSERT INTO work_tasks (id, project_id, title, notes, status, priority, \
                 assignee, created_by, created_at, updated_at, done_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
            )
            .bind(id)
            .bind(project_id)
            .bind(&title)
            .bind(&notes)
            .bind(&status)
            .bind(&priority)
            .bind(&assignee)
            .bind(&created_by)
            .bind(&created_at)
            .bind(&updated_at)
            .bind(done_at)
            .execute(&mut **tx)
            .await
            .with_context(|| format!("ghi work_tasks id={id}"))?;
            count += 1;
        }
    }
    if table_exists(conn, "work_notes") {
        let mut stmt = conn
            .prepare("SELECT id, task_id, author, text, created_at FROM work_notes ORDER BY id")
            .context("prepare work_notes")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })
            .context("query work_notes")?;
        for row in rows {
            let (id, task_id, author, text, created_at) = row.context("đọc hàng work_notes")?;
            sqlx::query(
                "INSERT INTO work_notes (id, task_id, author, text, created_at) \
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(id)
            .bind(task_id)
            .bind(&author)
            .bind(&text)
            .bind(&created_at)
            .execute(&mut **tx)
            .await
            .with_context(|| format!("ghi work_notes id={id}"))?;
            count += 1;
        }
    }
    println!("  work_*              {count} hàng");
    Ok(count)
}

/// Endpoint push là URL dài — chỉ in phần đầu để log không phình và không lộ id duy nhất.
fn truncate_for_log(s: &str) -> String {
    s.chars().take(48).collect()
}
