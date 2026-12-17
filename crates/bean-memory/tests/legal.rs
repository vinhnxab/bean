#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

// M42: sổ hồ sơ pháp lý — cùng ngữ nghĩa trên mọi cài đặt `Store` (K7).
//
// Bất biến canh ở đây:
// - Hồ sơ sinh ra luôn là `draft`; duyệt là đường duy nhất `draft → active`
//   (D39.3) và idempotent — lần duyệt thứ hai trả `false`, không ghi đè.
// - Chỉ hồ sơ ĐANG hiệu lực mới đánh dấu được `expired`/`terminated` (D39.4) —
//   không xoá bao giờ (lưu trữ ≥10 năm, NĐ 41/2018).
// - Ngày đảo (hết hạn < hiệu lực), đường dẫn tuyệt đối/`..`, title rỗng bị từ
//   chối ở store — tool không tự kiểm lại.

use bean_memory::traits::LegalStore as _;
use bean_memory::{
    LegalDocKind, LegalDocStatus, MemoryStore, NewLegalDocument, PostgresStore, Store, StoreError,
};

fn doc(title: &str) -> NewLegalDocument {
    NewLegalDocument {
        kind: LegalDocKind::Contract,
        title: title.into(),
        number: "HD-2026-001".into(),
        counterparty: "Công ty TNHH ABC".into(),
        signed_date: "2026-12-01".into(),
        effective_date: "2026-12-15".into(),
        expiry_date: "2027-12-14".into(),
        file_path: "hop-dong/hd-2026-001.pdf".into(),
        notes: String::new(),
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

/// Bộ test hành vi sổ pháp lý chạy cho **mọi** cài đặt `Store`.
async fn legal_behaviour(store: &dyn Store) {
    // ── Create: luôn là draft, validate chuẩn hoá ──
    let created = store
        .create_legal_document(&doc("Hợp đồng thuê văn phòng"), "agent:s1")
        .await
        .unwrap();
    assert_eq!(created.status, LegalDocStatus::Draft);
    assert_eq!(created.created_by, "agent:s1");
    assert!(created.approved_by.is_empty());

    // ── List + filter kind/status ──
    let all = store.list_legal_documents(None, None, 100).await.unwrap();
    assert_eq!(all.len(), 1);
    let by_kind = store
        .list_legal_documents(Some(LegalDocKind::License), None, 100)
        .await
        .unwrap();
    assert!(by_kind.is_empty());
    let by_status = store
        .list_legal_documents(None, Some(LegalDocStatus::Draft), 100)
        .await
        .unwrap();
    assert_eq!(by_status.len(), 1);

    // ── Approve: duy nhất draft → active, ghi người duyệt; idempotent ──
    let approved = store
        .approve_legal_document(created.id, "web:admin")
        .await
        .unwrap();
    assert!(approved);
    let after = store
        .list_legal_documents(None, Some(LegalDocStatus::Active), 100)
        .await
        .unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].approved_by, "web:admin");
    let second = store
        .approve_legal_document(created.id, "web:admin")
        .await
        .unwrap();
    assert!(!second, "duyệt lần hai phải no-op");

    // ── Set status: chỉ từ active, chỉ tới expired/terminated ──
    expect_validation(
        store
            .set_legal_document_status(created.id, LegalDocStatus::Active)
            .await
            .unwrap_err(),
        "expired",
    );
    let flagged = store
        .set_legal_document_status(created.id, LegalDocStatus::Expired)
        .await
        .unwrap();
    assert!(flagged);
    let terminated = store
        .set_legal_document_status(created.id, LegalDocStatus::Terminated)
        .await
        .unwrap_err();
    expect_validation(terminated, "hiệu lực");

    // ── Validation: title rỗng / ngày đảo / đường dẫn cấm ──
    expect_validation(
        store
            .create_legal_document(&doc("   "), "agent:s1")
            .await
            .unwrap_err(),
        "tên văn bản",
    );
    let mut reversed = doc("Hợp đồng ngày đảo");
    reversed.effective_date = "2027-12-15".into();
    reversed.expiry_date = "2027-01-01".into();
    expect_validation(
        store
            .create_legal_document(&reversed, "agent:s1")
            .await
            .unwrap_err(),
        "hết hạn",
    );
    let mut absolute = doc("Hợp đồng đường dẫn tuyệt đối");
    absolute.file_path = "/etc/passwd".into();
    expect_validation(
        store
            .create_legal_document(&absolute, "agent:s1")
            .await
            .unwrap_err(),
        "đường dẫn",
    );
    let mut traversal = doc("Hợp đồng path traversal");
    traversal.file_path = "hop-dong/../../etc/passwd".into();
    expect_validation(
        store
            .create_legal_document(&traversal, "agent:s1")
            .await
            .unwrap_err(),
        "đường dẫn",
    );

    // ── Draft chưa duyệt không đánh dấu được hết hạn (bỏ/sửa trực tiếp) ──
    let still_draft = store
        .create_legal_document(&doc("Hợp đồng nháp"), "agent:s1")
        .await
        .unwrap();
    expect_validation(
        store
            .set_legal_document_status(still_draft.id, LegalDocStatus::Expired)
            .await
            .unwrap_err(),
        "trạng thái",
    );

    // ── Id không tồn tại: no-op `false`, không lỗi ──
    assert!(
        !store
            .approve_legal_document(99_999, "web:admin")
            .await
            .unwrap()
    );
}

/// Test in-memory: toàn bộ hành vi sổ pháp lý.
#[tokio::test]
async fn memory_store_legal() {
    let store = MemoryStore::new();
    legal_behaviour(&store).await;
}

/// Test PostgreSQL: hành vi giống hệt + hồ sơ đã duyệt sống qua lần đóng/mở pool.
#[tokio::test]
async fn postgres_store_legal_survives_reopen() {
    let Some(pool) = open_pg("legal").await else {
        eprintln!("legal-test: không có PG — bỏ qua leg PostgreSQL");
        return;
    };
    let created = {
        let store = PostgresStore::new(pool.clone());
        legal_behaviour(&store).await;
        let doc = store
            .create_legal_document(
                &NewLegalDocument {
                    kind: LegalDocKind::License,
                    title: "Giấy chứng nhận đăng ký doanh nghiệp".into(),
                    number: "0101234567".into(),
                    counterparty: "Sở Kế hoạch và Đầu tư".into(),
                    signed_date: "2026-01-10".into(),
                    effective_date: "2026-01-10".into(),
                    expiry_date: String::new(),
                    file_path: String::new(),
                    notes: "persistence".into(),
                },
                "ui:admin",
            )
            .await
            .unwrap();
        assert!(
            store
                .approve_legal_document(doc.id, "web:admin")
                .await
                .unwrap()
        );
        doc.id
    };
    pool.close().await;

    // Mở lại pool hoàn toàn mới: hồ sơ active còn nguyên, không ai xoá được.
    let pool = bean_db::init_pool("postgresql://bean@localhost/bean_mem_legal?host=/tmp&port=5434")
        .await
        .unwrap();
    let store = PostgresStore::new(pool);
    let active = store
        .list_legal_documents(None, Some(LegalDocStatus::Active), 100)
        .await
        .unwrap();
    let found = active
        .iter()
        .find(|d| d.id == created)
        .expect("hồ sơ phải sống sót qua restart");
    assert_eq!(found.title, "Giấy chứng nhận đăng ký doanh nghiệp");
    assert_eq!(found.approved_by, "web:admin");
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
