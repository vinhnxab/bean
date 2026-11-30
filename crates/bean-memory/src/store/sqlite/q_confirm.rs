//! Truy vấn lịch sử quyết định xác nhận — bảng `confirm_log` (S4).
//!
//! Mỗi quyết định confirm ghi đúng **một** hàng: `confirm_id` UNIQUE nên lần ghi
//! đầu thắng, khớp quy tắc "ai phản hồi đầu tiên thắng" của registry. Bản ghi
//! là nguồn để lịch sử phiên (REST) render lại thẻ confirm đã chốt — xem pitfall
//! 16: trạng thái WS không phải nguồn sự thật.

use rusqlite::{Connection, params};

use bean_types::SessionId;

use super::migration::internal;
use crate::store::types::{ConfirmLogEntry, StoreError};

/// Ghi một quyết định confirm; trùng `confirm_id` thì bỏ qua (INSERT OR IGNORE).
pub(super) fn record_confirm(conn: &Connection, entry: &ConfirmLogEntry) -> Result<(), StoreError> {
    conn.execute(
        "INSERT OR IGNORE INTO confirm_log(\
           session_id, run_id, confirm_id, tool, risk, prompt, outcome, decided_by, role, \
           created_at, resolved_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            entry.session_id.get(),
            entry.run_id,
            entry.confirm_id,
            entry.tool,
            entry.risk,
            entry.prompt,
            entry.outcome,
            entry.decided_by,
            entry.role,
            entry.created_at,
            entry.resolved_at,
        ],
    )
    .map_err(internal)?;
    Ok(())
}

/// Mọi confirm đã giải quyết của một phiên, theo thời điểm resolve tăng dần —
/// UI ghép vào dòng thời gian tin nhắn theo `resolved_at`.
pub(super) fn list_session_confirms(
    conn: &Connection,
    session_id: SessionId,
) -> Result<Vec<ConfirmLogEntry>, StoreError> {
    let mut statement = conn
        .prepare(
            "SELECT session_id, run_id, confirm_id, tool, risk, prompt, outcome, decided_by, \
                    role, created_at, resolved_at \
             FROM confirm_log WHERE session_id = ?1 ORDER BY resolved_at, id",
        )
        .map_err(internal)?;
    let rows = statement
        .query_map(params![session_id.get()], |row| {
            Ok(ConfirmLogEntry {
                session_id: SessionId::new(row.get::<_, i64>(0)?),
                run_id: row.get(1)?,
                confirm_id: row.get(2)?,
                tool: row.get(3)?,
                risk: row.get(4)?,
                prompt: row.get(5)?,
                outcome: row.get(6)?,
                decided_by: row.get(7)?,
                role: row.get(8)?,
                created_at: row.get(9)?,
                resolved_at: row.get(10)?,
            })
        })
        .map_err(internal)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(internal)?);
    }
    Ok(out)
}
