#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

// Method gọi trên struct cụ thể cần sub-trait tương ứng trong scope.
// `list_tasks` nằm trên `SessionStore` (task gắn phiên), không phải `TaskStore`.
use bean_memory::traits::{McpClientStore, SessionStore as _, TaskStore};
use bean_memory::{MemoryStore, NewScheduledTask, PostgresStore, Store};

fn input() -> NewScheduledTask {
    NewScheduledTask {
        cron: "0 9 * * *".into(),
        prompt: "daily summary".into(),
        session_id: None,
        channel: "web".into(),
        chat_id: "web:admin".into(),
        allowed_tools: vec!["web_fetch".into()],
        next_run: "2026-09-26T09:00:00Z".into(),
        enabled: true,
    }
}

#[tokio::test]
async fn memory_store_task_crud() {
    let store = MemoryStore::new();
    let created = store.create_task(input()).await.unwrap();
    assert_eq!(created.id, 1);
    assert_eq!(store.list_tasks().await.unwrap().len(), 1);
    let toggled = store
        .set_task_enabled(created.id, false)
        .await
        .unwrap()
        .unwrap();
    assert!(!toggled.enabled);
    assert!(store.delete_task(created.id).await.unwrap());
    assert!(store.list_tasks().await.unwrap().is_empty());
}

/// Tạo DB riêng cho test trên cluster test (port 5434) rồi migrate; `None` khi máy
/// không có PG — test leg PG skip im lặng, `make check` vẫn xanh. Tên DB cố định
/// theo test (không có đầu vào ngoài mã nguồn — không có injection).
async fn open_pg(test_name: &str) -> Option<bean_db::DbPool> {
    // Nối qua Unix socket (`local all all trust` trong setup-db.sh) — TCP 127.0.0.1
    // chỉ trust cho `bean_test`, còn lại scram nên nối không mật khẩu bị từ chối.
    let base = "postgresql://bean@localhost";
    let admin = sqlx::postgres::PgPool::connect(&format!("{base}/postgres?host=/tmp&port=5434"))
        .await
        .ok()?;
    let mut drop_qb =
        sqlx::QueryBuilder::<sqlx::Postgres>::new("DROP DATABASE IF EXISTS \"bean_mem_");
    drop_qb.push(test_name);
    drop_qb.push("\" WITH (FORCE)");
    drop_qb.build().execute(&admin).await.ok()?;
    let mut create_qb = sqlx::QueryBuilder::<sqlx::Postgres>::new("CREATE DATABASE \"bean_mem_");
    create_qb.push(test_name);
    create_qb.push("\"");
    create_qb.build().execute(&admin).await.ok()?;
    admin.close().await;
    bean_db::init_pool(&format!("{base}/bean_mem_{test_name}?host=/tmp&port=5434"))
        .await
        .ok()
}

/// M33: thay `sqlite_store_task_crud_survives_reopen` — task phải sống qua lần
/// đóng/mở lại pool (tương đương khởi động lại tiến trình).
#[tokio::test]
async fn postgres_store_task_crud_survives_reopen() {
    let Some(pool) = open_pg("tasks").await else {
        eprintln!("tasks-test: không có PG — bỏ qua leg PostgreSQL");
        return;
    };
    let created = {
        let store = PostgresStore::new(pool.clone());
        let created = store.create_task(input()).await.unwrap();
        assert_eq!(store.list_tasks().await.unwrap().len(), 1);
        created
    };
    pool.close().await;

    // Mở lại pool hoàn toàn mới: dữ liệu còn nguyên.
    let pool = bean_db::init_pool("postgresql://bean@localhost/bean_mem_tasks?host=/tmp&port=5434")
        .await
        .unwrap();
    let reopened = PostgresStore::new(pool);
    let listed = reopened.list_tasks().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].prompt, "daily summary");
    assert_eq!(listed[0].allowed_tools, vec!["web_fetch".to_string()]);
    assert!(
        reopened
            .set_task_enabled(created.id, false)
            .await
            .unwrap()
            .is_some()
    );
    assert!(reopened.delete_task(created.id).await.unwrap());
}

// ---------------------------------------------------------------------------
// M25 — token client MCP: cùng ngữ nghĩa trên các bản cài đặt `Store` (K7), và
// sống sót qua lần mở lại DB.
// ---------------------------------------------------------------------------

/// Bộ test hành vi chạy cho **mọi** cài đặt `Store` — K7 ghi rõ các bản này dễ trôi
/// lệch nhau, nên mọi khác biệt phải được bắt ở đây chứ không phải lúc chạy thật.
async fn mcp_client_behaviour(store: &dyn Store) {
    let now = "2026-09-27T00:00:00+00:00";
    let hash_a = "a".repeat(64);
    let hash_b = "b".repeat(64);
    assert!(store.list_mcp_clients().await.unwrap().is_empty());

    store
        .create_mcp_client(&hash_a, "cline", "monitor", now, "")
        .await
        .unwrap();
    store
        .create_mcp_client(
            &hash_b,
            "ops",
            "finance-readonly",
            now,
            "2030-01-01T00:00:00+00:00",
        )
        .await
        .unwrap();
    let listed = store.list_mcp_clients().await.unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].name, "cline");
    assert_eq!(listed[0].role, "monitor");
    // `expires_at` rỗng ⇒ không hết hạn.
    assert!(listed[0].expires_at.is_empty());

    // Token đúng ⇒ tra ra client.
    let found = store
        .get_mcp_client(&hash_a, "2026-09-28T00:00:00+00:00")
        .await
        .unwrap()
        .expect("token đúng phải tra được");
    assert_eq!(found.name, "cline");
    // Token sai ⇒ `None` (không lỗi, không panic).
    assert!(
        store
            .get_mcp_client(&"c".repeat(64), "2026-09-28T00:00:00+00:00")
            .await
            .unwrap()
            .is_none()
    );
    // Token hết hạn ⇒ `None`.
    assert!(
        store
            .get_mcp_client(&hash_b, "2031-01-01T00:00:00+00:00")
            .await
            .unwrap()
            .is_none()
    );

    // Cấp lại cho cùng tên ⇒ token cũ mất hiệu lực, không tồn tại hai token cho
    // một client (nếu không, `revoke` sẽ chỉ xoá một trong hai).
    let hash_c = "c".repeat(64);
    store
        .create_mcp_client(&hash_c, "cline", "monitor", now, "")
        .await
        .unwrap();
    assert!(
        store
            .get_mcp_client(&hash_a, "2026-09-28T00:00:00+00:00")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        store
            .get_mcp_client(&hash_c, "2026-09-28T00:00:00+00:00")
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(store.list_mcp_clients().await.unwrap().len(), 2);

    // Thu hồi.
    assert!(store.delete_mcp_client("cline").await.unwrap());
    assert!(!store.delete_mcp_client("cline").await.unwrap());
    assert!(!store.delete_mcp_client("khong-co").await.unwrap());
    assert_eq!(store.list_mcp_clients().await.unwrap().len(), 1);
}

#[tokio::test]
async fn memory_store_mcp_clients() {
    mcp_client_behaviour(&MemoryStore::new()).await;
}

/// M33: thay `sqlite_store_mcp_clients_survive_reopen` — token client MCP phải
/// sống qua lần đóng/mở lại pool.
#[tokio::test]
async fn postgres_store_mcp_clients_survive_reopen() {
    let Some(pool) = open_pg("mcp").await else {
        eprintln!("mcp-test: không có PG — bỏ qua leg PostgreSQL");
        return;
    };
    {
        let store = PostgresStore::new(pool.clone());
        store
            .create_mcp_client(
                &"d".repeat(64),
                "cline",
                "monitor",
                "2026-09-27T00:00:00+00:00",
                "",
            )
            .await
            .unwrap();
    }
    pool.close().await;

    // Mở lại pool hoàn toàn mới: dữ liệu còn nguyên.
    let pool = bean_db::init_pool("postgresql://bean@localhost/bean_mem_mcp?host=/tmp&port=5434")
        .await
        .unwrap();
    let store = PostgresStore::new(pool);
    let found = store
        .get_mcp_client(&"d".repeat(64), "2026-09-28T00:00:00+00:00")
        .await
        .unwrap()
        .expect("token phải sống sót qua lần mở lại");
    assert_eq!(found.name, "cline");
    assert_eq!(store.list_mcp_clients().await.unwrap().len(), 1);
}
