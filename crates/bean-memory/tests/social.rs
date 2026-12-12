#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

// M37: sổ tài khoản mạng xã hội — cùng ngữ nghĩa trên mọi cài đặt `Store` (K7).
use bean_memory::traits::SocialStore as _;
use bean_memory::{MemoryStore, NewSocialAccount, PostgresStore, SocialAccountPatch, Store};

// `credential_env` có ràng buộc UNIQUE (một biến token chỉ thuộc một tài khoản) —
// mỗi input phải dùng tên env riêng, đúng như REST sinh lúc tạo thật.
fn input(platform: &str, label: &str, env: &str) -> NewSocialAccount {
    NewSocialAccount {
        platform: platform.into(),
        label: label.into(),
        handle: "@bean_official".into(),
        credential_env: env.into(),
        endpoint: String::new(),
        notes: String::new(),
    }
}

/// Bộ test hành vi chạy cho **mọi** cài đặt `Store`: CRUD, patch hợp nhất,
/// lọc `only_enabled`, và thứ tự list theo platform → label → id.
async fn social_behaviour(store: &dyn Store) {
    let x1 = store
        .create_social_account(&input("x", "X chính thức", "BEAN_SOCIAL_X1_TOKEN"))
        .await
        .unwrap();
    let fb = store
        .create_social_account(&input("facebook", "Fanpage", "BEAN_SOCIAL_FB_TOKEN"))
        .await
        .unwrap();
    let x2 = store
        .create_social_account(&input("x", "X phụ", "BEAN_SOCIAL_X2_TOKEN"))
        .await
        .unwrap();

    // Bản ghi tạo ra: enabled mặc định bật, thời điểm server sinh (không rỗng).
    assert_eq!(x1.id, 1);
    assert!(x1.enabled);
    assert!(!x1.created_at.is_empty());
    assert_eq!(x1.credential_env, "BEAN_SOCIAL_X1_TOKEN");

    // Thứ tự list: platform → label → id.
    let all = store.list_social_accounts(false).await.unwrap();
    let keys: Vec<(String, String)> = all
        .iter()
        .map(|a| (a.platform.clone(), a.label.clone()))
        .collect();
    assert_eq!(
        keys,
        vec![
            ("facebook".into(), "Fanpage".into()),
            ("x".into(), "X chính thức".into()),
            ("x".into(), "X phụ".into()),
        ]
    );

    // only_enabled cho đường publish: tắt fb là chỉ còn hai bản ghi X.
    assert!(
        store
            .update_social_account(
                fb.id,
                &SocialAccountPatch {
                    enabled: Some(false),
                    ..Default::default()
                }
            )
            .await
            .unwrap()
    );
    let enabled = store.list_social_accounts(true).await.unwrap();
    assert_eq!(enabled.len(), 2);
    assert!(enabled.iter().all(|a| a.platform == "x"));

    // Patch hợp nhất trên bản ghi hiện tại: chỉ đụng trường Some.
    let patched = {
        assert!(
            store
                .update_social_account(
                    x1.id,
                    &SocialAccountPatch {
                        label: Some("X brand".into()),
                        endpoint: Some("https://proxy.example/tweet".into()),
                        ..Default::default()
                    }
                )
                .await
                .unwrap()
        );
        let all = store.list_social_accounts(false).await.unwrap();
        all.into_iter()
            .find(|a| a.id == x1.id)
            .expect("x1 còn tồn tại")
    };
    assert_eq!(patched.label, "X brand");
    assert_eq!(patched.handle, "@bean_official"); // không đụng ⇒ giữ nguyên
    assert_eq!(patched.endpoint, "https://proxy.example/tweet");
    assert!(patched.updated_at >= x1.created_at);

    // Patch id không tồn tại ⇒ false, không lỗi.
    assert!(
        !store
            .update_social_account(
                9_999,
                &SocialAccountPatch {
                    enabled: Some(true),
                    ..Default::default()
                }
            )
            .await
            .unwrap()
    );

    // Xoá: true đúng một lần, false khi đã mất. `fb` chỉ bị tắt chứ không xoá
    // nên vẫn nằm trong list đầy đủ.
    assert!(store.delete_social_account(x2.id).await.unwrap());
    assert!(!store.delete_social_account(x2.id).await.unwrap());
    assert!(!store.delete_social_account(9_999).await.unwrap());
    assert_eq!(store.list_social_accounts(false).await.unwrap().len(), 2);
}

#[tokio::test]
async fn memory_store_social_crud() {
    social_behaviour(&MemoryStore::new()).await;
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

/// Dữ liệu phải sống qua lần đóng/mở lại pool (tương đương khởi động lại tiến trình).
#[tokio::test]
async fn postgres_store_social_crud_survives_reopen() {
    let Some(pool) = open_pg("social").await else {
        eprintln!("social-test: không có PG — bỏ qua leg PostgreSQL");
        return;
    };
    let created = {
        let store = PostgresStore::new(pool.clone());
        social_behaviour(&store).await;
        store
            .create_social_account(&input(
                "tiktok",
                "TikTok kênh chính",
                "BEAN_SOCIAL_TT_TOKEN",
            ))
            .await
            .unwrap()
    };
    pool.close().await;

    // Mở lại pool hoàn toàn mới: dữ liệu còn nguyên.
    let pool =
        bean_db::init_pool("postgresql://bean@localhost/bean_mem_social?host=/tmp&port=5434")
            .await
            .unwrap();
    let store = PostgresStore::new(pool);
    let listed = store.list_social_accounts(false).await.unwrap();
    let found = listed
        .iter()
        .find(|a| a.id == created.id)
        .expect("bản ghi phải sống sót");
    assert_eq!(found.platform, "tiktok");
    assert_eq!(found.label, "TikTok kênh chính");
    assert!(found.enabled);
}
