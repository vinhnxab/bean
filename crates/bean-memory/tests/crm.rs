#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

// M43: sổ CRM giai đoạn 1 — cùng ngữ nghĩa trên mọi cài đặt `Store` (K7).
//
// Bất biến canh ở đây:
// - Liên hệ sinh ra luôn là `active`; archive là đường duy nhất
//   `active → archived` và idempotent — lần archive thứ hai trả `false`.
// - KHÔNG có delete: liên hệ archived ẩn khỏi danh sách mặc định nhưng vẫn
//   đọc được khi hỏi tường minh, lượt tiếp xúc giữ nguyên.
// - Lượt tiếp xúc mới nhất đứng trước; followups_due lấy lượt MỚI NHẤT của
//   mỗi liên hệ chưa lưu trữ có mốc trong cửa sổ `as_of + days_ahead`.
// - Name rỗng, email thiếu `@`, ngày sai định dạng bị từ chối ở store — tool
//   không tự kiểm lại.

use bean_memory::traits::CrmStore as _;
use bean_memory::{
    CrmStatus, CrmTouch, MemoryStore, NewCrmContact, NewCrmTouch, PostgresStore, Store, StoreError,
};

fn contact(name: &str, company: &str, email: &str) -> NewCrmContact {
    NewCrmContact {
        name: name.into(),
        company: company.into(),
        email: email.into(),
        phone: String::new(),
        notes: String::new(),
    }
}

fn touch(contact_id: i64, summary: &str, next_action: &str, next_action_date: &str) -> NewCrmTouch {
    NewCrmTouch {
        contact_id,
        summary: summary.into(),
        next_action: next_action.into(),
        next_action_date: next_action_date.into(),
    }
}

fn expect_validation(error: StoreError, needle: &str) {
    match error {
        StoreError::Validation(message) => {
            assert!(
                message.contains(needle),
                "thông điệp thiếu `{needle}`: {message}"
            );
        }
        other => panic!("mong StoreError::Validation, nhận: {other:?}"),
    }
}

/// Bộ test hành vi sổ CRM chạy cho **mọi** cài đặt `Store`.
async fn crm_behaviour(store: &dyn Store) {
    // ── Create: luôn là active, ghi người tạo ──
    let alice = store
        .create_crm_contact(
            &contact("Nguyễn Văn An", "Công ty ABC", "an@abc.vn"),
            "agent:s1",
        )
        .await
        .unwrap();
    assert_eq!(alice.status, CrmStatus::Active);
    assert_eq!(alice.created_by, "agent:s1");
    assert!(!alice.created_at.is_empty());

    // ── Get + list + query khớp name/company/email ──
    let fetched = store.get_crm_contact(alice.id).await.unwrap();
    assert_eq!(
        fetched.as_ref().map(|c| c.name.as_str()),
        Some("Nguyễn Văn An")
    );
    assert!(store.get_crm_contact(99_999).await.unwrap().is_none());
    let bob = store
        .create_crm_contact(
            &contact("Trần Thị Bích", "Hãng XYZ", "bich@xyz.vn"),
            "agent:s1",
        )
        .await
        .unwrap();
    let all = store.list_crm_contacts(None, false, 100).await.unwrap();
    assert_eq!(all.len(), 2);
    let by_name = store
        .list_crm_contacts(Some("ABC"), false, 100)
        .await
        .unwrap();
    assert_eq!(by_name.len(), 1);
    assert_eq!(by_name[0].id, alice.id);
    let by_email = store
        .list_crm_contacts(Some("bich@"), false, 100)
        .await
        .unwrap();
    assert_eq!(by_email.len(), 1);
    assert_eq!(by_email[0].id, bob.id);

    // ── Validation: name rỗng / email thiếu `@` ──
    expect_validation(
        store
            .create_crm_contact(&contact("   ", "Công ty", "ok@cn.vn"), "agent:s1")
            .await
            .unwrap_err(),
        "tên liên hệ",
    );
    expect_validation(
        store
            .create_crm_contact(&contact("Email xấu", "", "khong-co-at"), "agent:s1")
            .await
            .unwrap_err(),
        "email",
    );

    // ── Touch: mới nhất đứng trước; liên hệ phải tồn tại ──
    let first = store
        .create_crm_touch(
            &touch(alice.id, "cuộc gọi đầu", "gửi báo giá", "2026-12-20"),
            "agent:s1",
        )
        .await
        .unwrap();
    let second = store
        .create_crm_touch(
            &touch(alice.id, "họp demo", "ký hợp đồng", "2026-12-22"),
            "agent:s1",
        )
        .await
        .unwrap();
    assert!(second.id > first.id);
    let touches: Vec<CrmTouch> = store.list_crm_touches(alice.id, 10).await.unwrap();
    assert_eq!(touches.len(), 2);
    assert_eq!(
        touches[0].id, second.id,
        "lượt tiếp xúc mới nhất phải đứng trước"
    );
    assert_eq!(touches[1].id, first.id);
    let limited = store.list_crm_touches(alice.id, 1).await.unwrap();
    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].id, second.id);
    expect_validation(
        store
            .create_crm_touch(&touch(99_999, "lẻ loi", "", ""), "agent:s1")
            .await
            .unwrap_err(),
        "không tồn tại",
    );

    // ── Touch validation: summary rỗng / ngày sai định dạng ──
    expect_validation(
        store
            .create_crm_touch(&touch(alice.id, "   ", "", ""), "agent:s1")
            .await
            .unwrap_err(),
        "tóm tắt",
    );
    expect_validation(
        store
            .create_crm_touch(&touch(alice.id, "hợp lệ", "", "20/12/2026"), "agent:s1")
            .await
            .unwrap_err(),
        "YYYY-MM-DD",
    );

    // ── Followups: cửa sổ as_of + days_ahead, lượt MỚI NHẤT của liên hệ ──
    // as_of = 2026-12-17, days_ahead = 7 → deadline 2026-12-24; touch mới
    // nhất của Alice (2026-12-22) nằm trong cửa sổ.
    let due = store.crm_followups_due("2026-12-17", 7, 100).await.unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].0.id, alice.id);
    assert_eq!(due[0].1.id, second.id);
    // Bob có touch ngoài cửa sổ (2027-01-05) → không vào danh sách.
    store
        .create_crm_touch(
            &touch(bob.id, "email giới thiệu", "gọi lại", "2027-01-05"),
            "agent:s1",
        )
        .await
        .unwrap();
    let due = store.crm_followups_due("2026-12-17", 7, 100).await.unwrap();
    assert_eq!(due.len(), 1, "touch ngoài cửa sổ không được vào followups");
    assert_eq!(due[0].0.id, alice.id);
    // Mở rộng cửa sổ 30 ngày → Bob vào.
    let wide = store
        .crm_followups_due("2026-12-17", 30, 100)
        .await
        .unwrap();
    assert_eq!(wide.len(), 2);
    // Touch không có mốc (rỗng) không bao giờ vào followups.
    store
        .create_crm_touch(&touch(bob.id, "ghi nhận chung", "", ""), "agent:s1")
        .await
        .unwrap();
    let wide = store
        .crm_followups_due("2026-12-17", 30, 100)
        .await
        .unwrap();
    assert_eq!(wide.len(), 2);
    // `limit` chặn trên, liên hệ id nhỏ đứng trước.
    let clipped = store.crm_followups_due("2026-12-17", 30, 1).await.unwrap();
    assert_eq!(clipped.len(), 1);
    assert_eq!(clipped[0].0.id, alice.id);
    // as_of sai định dạng bị từ chối.
    expect_validation(
        store
            .crm_followups_due("17/12/2026", 7, 100)
            .await
            .unwrap_err(),
        "YYYY-MM-DD",
    );

    // ── Archive: đường một chiều active → archived, idempotent ──
    assert!(store.archive_crm_contact(alice.id).await.unwrap());
    assert!(
        !store.archive_crm_contact(alice.id).await.unwrap(),
        "archive lần hai phải no-op"
    );
    assert!(!store.archive_crm_contact(99_999).await.unwrap());
    // Archived ẩn khỏi danh sách mặc định, hiện khi hỏi tường minh.
    let active = store.list_crm_contacts(None, false, 100).await.unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, bob.id);
    let with_archived = store.list_crm_contacts(None, true, 100).await.unwrap();
    assert_eq!(with_archived.len(), 2);
    // Archived không còn vào followups dù touch có mốc trong cửa sổ.
    let due = store.crm_followups_due("2026-12-20", 7, 100).await.unwrap();
    assert!(due.iter().all(|(contact, _)| contact.id != alice.id));
}

/// Test in-memory: toàn bộ hành vi sổ CRM.
#[tokio::test]
async fn memory_store_crm() {
    let store = MemoryStore::new();
    crm_behaviour(&store).await;
}

/// Test PostgreSQL: hành vi giống hệt + liên hệ/lượt tiếp xúc sống qua lần
/// đóng/mở pool.
#[tokio::test]
async fn postgres_store_crm_survives_reopen() {
    let Some(pool) = open_pg("crm").await else {
        eprintln!("crm-test: không có PG — bỏ qua leg PostgreSQL");
        return;
    };
    let created_id = {
        let store = PostgresStore::new(pool.clone());
        crm_behaviour(&store).await;
        let created = store
            .create_crm_contact(&contact("Lê Văn C", "", "c@example.com"), "ui:admin")
            .await
            .unwrap();
        store
            .create_crm_touch(
                &touch(created.id, "onboarding", "gửi tài liệu", "2026-12-19"),
                "ui:admin",
            )
            .await
            .unwrap();
        assert!(store.archive_crm_contact(created.id).await.unwrap());
        created.id
    };
    pool.close().await;

    // Mở lại pool hoàn toàn mới: liên hệ archived + touch còn nguyên.
    let pool = bean_db::init_pool("postgresql://bean@localhost/bean_mem_crm?host=/tmp&port=5434")
        .await
        .unwrap();
    let store = PostgresStore::new(pool);
    let archived = store.list_crm_contacts(None, true, 100).await.unwrap();
    let found = archived
        .iter()
        .find(|c| c.id == created_id)
        .expect("liên hệ phải sống sót qua restart");
    assert_eq!(found.status, CrmStatus::Archived);
    let touches = store.list_crm_touches(created_id, 10).await.unwrap();
    assert_eq!(touches.len(), 1);
    assert_eq!(touches[0].summary, "onboarding");
}

/// Tạo DB riêng cho test trên cluster test (port 5434) rồi migrate; `None` khi máy
/// không có PG — test leg PG skip im lặng, `make check` vẫn xanh. Tên DB cố định
/// theo test (không có đầu vào ngoài mã nguồn — không có injection).
async fn open_pg(test_name: &str) -> Option<bean_db::DbPool> {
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
