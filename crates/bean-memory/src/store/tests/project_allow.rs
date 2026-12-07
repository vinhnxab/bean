//! Allowlist "Luôn cho phép (project)" (D32) — cùng hợp đồng trên **các** bản:
//! UPSERT theo (project, tool), revoke idempotent.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::traits::ProjectAllowStore;
use crate::{MemoryStore, Store};

/// Hợp đồng chung: trống → allow → UPSERT → revoke (idempotent) → tách bạch
/// giữa các (project, tool).
async fn flow(store: &impl Store) {
    // Chưa có gì: chưa allowed, danh sách rỗng.
    assert!(
        !store
            .project_tool_allowed("default", "write_file")
            .await
            .unwrap()
    );
    assert!(store.project_tool_allows().await.unwrap().is_empty());

    // Duyệt một tool cho project.
    store
        .allow_tool_for_project("default", "write_file", "web:admin")
        .await
        .unwrap();
    assert!(
        store
            .project_tool_allowed("default", "write_file")
            .await
            .unwrap()
    );

    // Duyệt lại cùng (project, tool) là UPSERT: một dòng, created_by mới.
    store
        .allow_tool_for_project("default", "write_file", "cli:local")
        .await
        .unwrap();
    let rows = store.project_tool_allows().await.unwrap();
    assert_eq!(rows.len(), 1, "UPSERT không sinh dòng mới: {rows:?}");
    assert_eq!(rows[0].created_by, "cli:local");

    // (project, tool) khác thì độc lập.
    store
        .allow_tool_for_project("default", "edit_file", "web:admin")
        .await
        .unwrap();
    store
        .allow_tool_for_project("bean-world", "write_file", "web:admin")
        .await
        .unwrap();
    assert!(
        store
            .project_tool_allowed("default", "edit_file")
            .await
            .unwrap()
    );
    assert!(
        store
            .project_tool_allowed("bean-world", "write_file")
            .await
            .unwrap()
    );
    assert!(
        !store
            .project_tool_allowed("bean-world", "edit_file")
            .await
            .unwrap()
    );
    assert!(
        !store
            .project_tool_allowed("khac", "write_file")
            .await
            .unwrap()
    );

    // Danh sách sort ổn định theo (project, tool); `created_at` do store sinh
    // nên chỉ kiểm tra có mặt, không ép giá trị thời gian.
    let rows = store.project_tool_allows().await.unwrap();
    let keys: Vec<(String, String, String)> = rows
        .iter()
        .map(|row| {
            (
                row.project.clone(),
                row.tool.clone(),
                row.created_by.clone(),
            )
        })
        .collect();
    assert_eq!(
        keys,
        vec![
            (
                "bean-world".to_string(),
                "write_file".to_string(),
                "web:admin".to_string()
            ),
            (
                "default".to_string(),
                "edit_file".to_string(),
                "web:admin".to_string()
            ),
            (
                "default".to_string(),
                "write_file".to_string(),
                "cli:local".to_string()
            ),
        ],
        "sort theo (project, tool)"
    );
    assert!(rows.iter().all(|row| !row.created_at.is_empty()));

    // Thu hồi: true khi có dòng, false khi gọi nữa (idempotent).
    assert!(
        store
            .revoke_project_tool_allow("default", "write_file")
            .await
            .unwrap()
    );
    assert!(
        !store
            .project_tool_allowed("default", "write_file")
            .await
            .unwrap()
    );
    assert!(
        !store
            .revoke_project_tool_allow("default", "write_file")
            .await
            .unwrap()
    );
    // Tool khác của cùng project không bị xoá oan.
    assert!(
        store
            .project_tool_allowed("default", "edit_file")
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn project_allow_lifecycle_in_both_stores() {
    // In-memory: cùng hợp đồng nghiệp vụ.
    flow(&MemoryStore::new()).await;
    // M32: leg PostgreSQL — q_project_allow.rs (UPSERT (project, tool), revoke
    // idempotent, sort ổn định, created_at do store sinh không rỗng).
    if let Some(pg) = super::pg::open().await {
        flow(&*pg).await;
        let rows = pg.project_tool_allows().await.unwrap();
        assert!(
            rows.iter().all(|row| !row.created_at.is_empty()),
            "created_at do store sinh"
        );
    }
}
