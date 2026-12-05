//! Pragma, migration và tiện ích dùng chung cho các truy vấn SQLite.
//!
//! # Vì sao tách riêng
//!
//! Migration theo `user_version` là **một chuỗi lịch sử** (mục 8.1) — đọc nó cần thấy
//! đủ các phiên bản trước, và khi debug "sai ở đâu" người ta cũng chỉ cần đọc file này.
//! Trước khi tách nó nằm lẫn trong khối hàm truy vấn, khiến việc tìm "phiên bản schema
//! hiện tại là bao nhiêu" phải lướt qua hàng trăm dòng SQL khác.

use std::time::Duration;

use rusqlite::Connection;

use super::schema::{PRAGMA_SQL, SCHEMA_SQL};
use crate::store::types::StoreError;
// ---------------------------------------------------------------------------
// Pragma, migration, tiện ích
// ---------------------------------------------------------------------------

/// PRAGMA cho connection reader (K4) — xem [`configure_reader`].
const READER_PRAGMA_SQL: &str = "PRAGMA foreign_keys = ON; PRAGMA query_only = ON;";

pub(crate) fn configure(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(PRAGMA_SQL).map_err(internal)?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(internal)?;
    register_sql_functions(conn)?;
    Ok(())
}

/// Cấu hình connection **chỉ đọc** của worker reader (K4).
///
/// Không đặt lại `journal_mode` — WAL là thuộc tính bền của file DB, writer đã
/// bật trong [`configure`]. `query_only` chặn ghi ở mức SQL: nếu định tuyến sai
/// cho một lệnh ghi lọt reader, lệnh đó lỗi lộ ngay (trong test lẫn production)
/// thay vì im lặng ghi lệch. `busy_timeout` giữ nguyên 5s như writer vì reader
/// vẫn phải chờ khoá khi WAL đang checkpoint.
pub(crate) fn configure_reader(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(READER_PRAGMA_SQL).map_err(internal)?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(internal)?;
    register_sql_functions(conn)?;
    Ok(())
}

/// Đăng ký hàm SQL riêng của Bean trên một connection.
///
/// # Vì sao cần `bean_lower` (K7)
///
/// `LIKE` của SQLite chỉ gập hoa/thường cho **ASCII**, nên tìm tiêu đề phiên
/// "TỔNG" không thấy "Tổng" — trong khi `MemoryStore` dùng
/// `str::to_lowercase()` (Unicode) và khớp. Hai bản cài đặt phải cùng ngữ nghĩa
/// (K7): đăng ký hàm lower Unicode-aware của Rust và dùng trong
/// `list_sessions`, MemoryStore giữ nguyên. Tên `bean_lower` thay vì ghi đè
/// `lower` dựng sẵn để không ảnh hưởng mọi truy vấn khác — hàm này chỉ phục vụ
/// tìm tiêu đề phiên.
fn register_sql_functions(conn: &Connection) -> Result<(), StoreError> {
    use rusqlite::functions::FunctionFlags;
    use rusqlite::types::Value;

    conn.create_scalar_function(
        "bean_lower",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |context| {
            use rusqlite::types::ValueRef;
            match context.get_raw(0) {
                ValueRef::Null => Ok(Value::Null),
                other => Ok(Value::Text(other.as_str()?.to_lowercase())),
            }
        },
    )
    .map_err(internal)
}

/// Migration tuần tự theo `user_version` (agents.md mục 8.1).
pub(super) fn run_migration(conn: &Connection) -> Result<(), StoreError> {
    let mut version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(internal)?;
    if version < 1 {
        conn.execute_batch(SCHEMA_SQL).map_err(|err| {
            StoreError::Internal(format!(
                "migration v1 thất bại (thiếu FTS5 trong SQLite?): {err}"
            ))
        })?;
        conn.pragma_update(None, "user_version", 1)
            .map_err(internal)?;
        version = 1;
    }
    if version < 2 {
        add_column_if_missing(conn, "sessions", "user_id", "TEXT NOT NULL DEFAULT ''")?;
        add_column_if_missing(
            conn,
            "outbox",
            "next_attempt_at",
            "TEXT NOT NULL DEFAULT ''",
        )?;
        add_column_if_missing(conn, "outbox", "last_error", "TEXT NOT NULL DEFAULT ''")?;
        conn.execute_batch(
            "UPDATE outbox SET next_attempt_at = created_at WHERE next_attempt_at = '';
             CREATE INDEX IF NOT EXISTS outbox_due ON outbox(next_attempt_at, id);",
        )
        .map_err(|err| StoreError::Internal(format!("migration v2 outbox thất bại: {err}")))?;
        conn.pragma_update(None, "user_version", 2)
            .map_err(internal)?;
        version = 2;
    }
    if version < 3 {
        add_column_if_missing(
            conn,
            "web_sessions",
            "user_id",
            "TEXT NOT NULL DEFAULT 'web:admin'",
        )?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS usage (
               day TEXT PRIMARY KEY,
               input_tokens INTEGER NOT NULL DEFAULT 0,
               output_tokens INTEGER NOT NULL DEFAULT 0
             );
             CREATE INDEX IF NOT EXISTS web_sessions_expiry ON web_sessions(expires_at);",
        )
        .map_err(|err| StoreError::Internal(format!("migration v3 web/usage thất bại: {err}")))?;
        conn.pragma_update(None, "user_version", 3)
            .map_err(internal)?;
        version = 3;
    }
    if version < 4 {
        add_column_if_missing(
            conn,
            "scheduled_tasks",
            "session_id",
            "INTEGER REFERENCES sessions(id)",
        )?;
        add_column_if_missing(
            conn,
            "scheduled_tasks",
            "created_at",
            "TEXT NOT NULL DEFAULT ''",
        )?;
        add_column_if_missing(conn, "scheduled_tasks", "last_run_at", "TEXT")?;
        add_column_if_missing(
            conn,
            "scheduled_tasks",
            "last_status",
            "TEXT NOT NULL DEFAULT 'pending'",
        )?;
        conn.execute_batch(
            "UPDATE scheduled_tasks
                SET created_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
              WHERE created_at = '';
             CREATE INDEX IF NOT EXISTS scheduled_tasks_due
               ON scheduled_tasks(enabled, next_run, id);",
        )
        .map_err(|err| StoreError::Internal(format!("migration v4 scheduler thất bại: {err}")))?;
        conn.pragma_update(None, "user_version", 4)
            .map_err(internal)?;
        version = 4;
    }
    if version < 5 {
        // M21.7: ngân sách token tách theo role. `IF NOT EXISTS` ⇒ chạy lại vô hại, kể cả
        // DB mới đã có bảng này trong `SCHEMA_SQL` (migration v1).
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS usage_by_role (
               day TEXT NOT NULL,
               role TEXT NOT NULL,
               input_tokens INTEGER NOT NULL DEFAULT 0,
               output_tokens INTEGER NOT NULL DEFAULT 0,
               PRIMARY KEY (day, role)
             );",
        )
        .map_err(|err| {
            StoreError::Internal(format!("migration v5 usage_by_role thất bại: {err}"))
        })?;
        conn.pragma_update(None, "user_version", 5)
            .map_err(internal)?;
        version = 5;
    }
    if version < 6 {
        // M25: token client MCP (chỉ lưu hash). `IF NOT EXISTS` ⇒ chạy lại vô hại, kể cả
        // DB mới đã có bảng này trong `SCHEMA_SQL` (migration v1).
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS mcp_clients (
               token_hash TEXT PRIMARY KEY,
               name TEXT NOT NULL UNIQUE,
               role TEXT NOT NULL,
               created_at TEXT NOT NULL,
               expires_at TEXT NOT NULL DEFAULT ''
             );",
        )
        .map_err(|err| StoreError::Internal(format!("migration v6 mcp_clients thất bại: {err}")))?;
        conn.pragma_update(None, "user_version", 6)
            .map_err(internal)?;
        version = 6;
    }
    if version < 7 {
        // Runtime enable/disable tool qua UI (xem `schema.rs` — hàng tồn tại = tool bị tắt).
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS tool_overrides (
               name TEXT PRIMARY KEY,
               updated_at TEXT NOT NULL,
               updated_by TEXT NOT NULL DEFAULT ''
             );",
        )
        .map_err(|err| {
            StoreError::Internal(format!("migration v7 tool_overrides thất bại: {err}"))
        })?;
        conn.pragma_update(None, "user_version", 7)
            .map_err(internal)?;
        version = 7;
    }
    if version < 8 {
        // Runtime toggle 2 chiều: hàng tồn tại = override, cột `enabled` 0/1 quyết
        // định (thắng seed `[tools].enabled`). Hàng từ v7 (tồn tại = bị tắt) giữ
        // nguyên ý — thành `enabled = 0`.
        add_column_if_missing(
            conn,
            "tool_overrides",
            "enabled",
            "INTEGER NOT NULL DEFAULT 0",
        )?;
        conn.pragma_update(None, "user_version", 8)
            .map_err(internal)?;
        version = 8;
    }
    if version < 9 {
        // Web Push (VAPID): subscription trình duyệt đăng ký nhận thông báo khi
        // tab đã đóng. `IF NOT EXISTS` ⇒ chạy lại vô hại. Không index thêm —
        // số subscription là hàng chục, full scan rẻ hơn cả index.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS push_subscriptions (
               endpoint TEXT PRIMARY KEY,
               p256dh TEXT NOT NULL,
               auth TEXT NOT NULL,
               user_agent TEXT NOT NULL DEFAULT '',
               created_at TEXT NOT NULL,
               failure_count INTEGER NOT NULL DEFAULT 0
             );",
        )
        .map_err(|err| {
            StoreError::Internal(format!("migration v9 push_subscriptions thất bại: {err}"))
        })?;
        conn.pragma_update(None, "user_version", 9)
            .map_err(internal)?;
    }
    if version < 10 {
        // Bean World: bảng điều khiển công việc (projects → tasks → notes).
        // `IF NOT EXISTS` ⇒ chạy lại vô hại; FK CASCADE xoá notes cùng task,
        // xoá project cùng toàn bộ task của nó.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS work_projects (
               id INTEGER PRIMARY KEY,
               name TEXT NOT NULL UNIQUE,
               description TEXT NOT NULL DEFAULT '',
               status TEXT NOT NULL DEFAULT 'active',
               created_at TEXT NOT NULL,
               updated_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS work_tasks (
               id INTEGER PRIMARY KEY,
               project_id INTEGER NOT NULL REFERENCES work_projects(id) ON DELETE CASCADE,
               title TEXT NOT NULL,
               notes TEXT NOT NULL DEFAULT '',
               status TEXT NOT NULL DEFAULT 'open',
               priority TEXT NOT NULL DEFAULT 'normal',
               assignee TEXT NOT NULL DEFAULT '',
               created_by TEXT NOT NULL DEFAULT '',
               created_at TEXT NOT NULL,
               updated_at TEXT NOT NULL,
               done_at TEXT
             );
             CREATE INDEX IF NOT EXISTS work_tasks_project
               ON work_tasks(project_id, status);
             CREATE INDEX IF NOT EXISTS work_tasks_assignee
               ON work_tasks(assignee, status);
             CREATE TABLE IF NOT EXISTS work_notes (
               id INTEGER PRIMARY KEY,
               task_id INTEGER NOT NULL REFERENCES work_tasks(id) ON DELETE CASCADE,
               author TEXT NOT NULL DEFAULT '',
               text TEXT NOT NULL,
               created_at TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS work_notes_task ON work_notes(task_id, id);",
        )
        .map_err(|err| StoreError::Internal(format!("migration v10 bean world thất bại: {err}")))?;
        conn.pragma_update(None, "user_version", 10)
            .map_err(internal)?;
    }
    if version < 11 {
        // S4: lịch sử quyết định xác nhận gắn với phiên. `IF NOT EXISTS` ⇒ chạy lại
        // vô hại, kể cả DB mới đã có bảng này trong `SCHEMA_SQL` (migration v1).
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS confirm_log (
               id INTEGER PRIMARY KEY,
               session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
               run_id TEXT NOT NULL DEFAULT '',
               confirm_id TEXT NOT NULL UNIQUE,
               tool TEXT NOT NULL DEFAULT '',
               risk TEXT NOT NULL DEFAULT 'confirm',
               prompt TEXT NOT NULL,
               outcome TEXT NOT NULL,
               decided_by TEXT NOT NULL DEFAULT '',
               role TEXT NOT NULL DEFAULT '',
               created_at TEXT NOT NULL,
               resolved_at TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS confirm_log_session
               ON confirm_log(session_id, resolved_at);",
        )
        .map_err(|err| {
            StoreError::Internal(format!("migration v11 confirm_log thất bại: {err}"))
        })?;
        conn.pragma_update(None, "user_version", 11)
            .map_err(internal)?;
    }
    if version < 12 {
        // D32: "Luôn cho phép (project)" — tool `Confirm` được duyệt bền vững theo
        // project. `IF NOT EXISTS` ⇒ chạy lại vô hại, kể cả DB mới đã có bảng này
        // trong `SCHEMA_SQL` (migration v1).
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS project_tool_allows (
               project TEXT NOT NULL,
               tool TEXT NOT NULL,
               created_at TEXT NOT NULL,
               created_by TEXT NOT NULL DEFAULT '',
               PRIMARY KEY (project, tool)
             );",
        )
        .map_err(|err| {
            StoreError::Internal(format!("migration v12 project_tool_allows thất bại: {err}"))
        })?;
        conn.pragma_update(None, "user_version", 12)
            .map_err(internal)?;
    }
    if version < 13 {
        // Giai đoạn đo lường: ngân sách token/ngay theo model.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS usage_by_model (
               day TEXT NOT NULL,
               model TEXT NOT NULL,
               input_tokens INTEGER NOT NULL DEFAULT 0,
               output_tokens INTEGER NOT NULL DEFAULT 0,
               PRIMARY KEY (day, model)
             );",
        )
        .map_err(|err| {
            StoreError::Internal(format!("migration v13 usage_by_model thất bại: {err}"))
        })?;
        conn.pragma_update(None, "user_version", 13)
            .map_err(internal)?;
    }
    Ok(())
}

fn add_column_if_missing(
    conn: &Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), StoreError> {
    let mut statement = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(internal)?;
    let mut rows = statement.query([]).map_err(internal)?;
    while let Some(row) = rows.next().map_err(internal)? {
        let name: String = row.get(1).map_err(internal)?;
        if name == column {
            return Ok(());
        }
    }
    conn.execute_batch(&format!(
        "ALTER TABLE {table} ADD COLUMN {column} {definition}"
    ))
    .map_err(|err| {
        StoreError::Internal(format!(
            "migration thêm cột {table}.{column} thất bại: {err}"
        ))
    })
}

/// Bọc lỗi SQLite; nội dung lỗi chỉ chứa mã/khai báo SQL, **không** chứa dữ liệu hội thoại.
pub(super) fn internal(err: rusqlite::Error) -> StoreError {
    StoreError::Internal(format!("SQLite: {err}"))
}
