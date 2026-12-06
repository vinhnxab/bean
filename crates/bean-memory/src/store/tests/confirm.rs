//! S4: sổ `confirm_log` — quyết định confirm phải còn dấu vết bền để thẻ duyệt
//! hiện lại trong lịch sử phiên. Hợp đồng chung hai bản cài đặt.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use bean_types::SessionId;
use tempfile::TempDir;

use super::open;
use crate::store::{ConfirmLogEntry, MemoryStore, Store};

fn entry(session: SessionId, confirm_id: &str, outcome: &str) -> ConfirmLogEntry {
    ConfirmLogEntry {
        session_id: session,
        run_id: format!("run-{confirm_id}"),
        confirm_id: confirm_id.to_string(),
        tool: "write_file".to_string(),
        risk: "confirm".to_string(),
        prompt: "write_file path=ghi-chu.md".to_string(),
        outcome: outcome.to_string(),
        decided_by: "web:admin".to_string(),
        role: "developer".to_string(),
        created_at: "2026-11-30T01:00:00+00:00".to_string(),
        resolved_at: "2026-11-30T01:00:05+00:00".to_string(),
    }
}

async fn flow(store: &dyn Store) {
    let session = store
        .ensure_session("web", "u1", "phiên thử")
        .await
        .unwrap();
    let other = store
        // chat_id khác ⇒ session khác (cùng channel "web").
        .ensure_session("web", "u2", "phiên khác")
        .await
        .unwrap();

    store
        .record_confirm(&entry(session, "c-1", "allowed"))
        .await
        .unwrap();
    store
        .record_confirm(&entry(session, "c-2", "denied"))
        .await
        .unwrap();
    // Quyết định hệ thống: decided_by rỗng.
    let expired = ConfirmLogEntry {
        outcome: "expired".to_string(),
        decided_by: String::new(),
        ..entry(session, "c-3", "expired")
    };
    store.record_confirm(&expired).await.unwrap();
    // Session khác — phải bị lọc khỏi danh sách của `session`.
    store
        .record_confirm(&entry(other, "c-4", "allowed"))
        .await
        .unwrap();

    // UNIQUE confirm_id: ghi lại không đè bản đầu (quy tắc "ai phản hồi đầu tiên thắng").
    let overwritten = ConfirmLogEntry {
        outcome: "denied".to_string(),
        ..entry(session, "c-1", "allowed")
    };
    store.record_confirm(&overwritten).await.unwrap();

    let rows = store.list_session_confirms(session).await.unwrap();
    assert_eq!(
        rows.len(),
        3,
        "3 confirm của session này, c-1 trùng bị bỏ qua"
    );
    assert_eq!(rows[0].confirm_id, "c-1");
    assert_eq!(
        rows[0].outcome, "allowed",
        "bản ghi đầu thắng, không bị ghi đè"
    );
    assert_eq!(rows[0].decided_by, "web:admin");
    assert_eq!(rows[1].confirm_id, "c-2");
    assert_eq!(rows[1].outcome, "denied");
    assert_eq!(rows[2].confirm_id, "c-3");
    assert_eq!(rows[2].outcome, "expired");
    assert!(
        rows[2].decided_by.is_empty(),
        "hết hạn do hệ thống, không ai quyết"
    );

    let other_rows = store.list_session_confirms(other).await.unwrap();
    assert_eq!(other_rows.len(), 1);
    assert_eq!(other_rows[0].confirm_id, "c-4");
}

#[tokio::test]
async fn confirm_log_persists_and_lists_in_both_stores() {
    let dir = TempDir::new().unwrap();
    flow(&open(&dir)).await;
    flow(&MemoryStore::new()).await;
    // M32: leg PostgreSQL — q_confirm.rs (ON CONFLICT DO NOTHING, first-wins).
    if let Some(pg) = super::pg::open().await {
        flow(&*pg).await;
    }
}
