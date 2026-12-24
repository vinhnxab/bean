//! Leg PostgreSQL cho contract test (M32).
//!
//! # Mô hình
//!
//! Các flow hợp đồng ở `confirm.rs`, `parity.rs`, `session.rs`, `messages.rs`,
//! `project_allow.rs`, `work.rs` đã viết theo kiểu `async fn flow(store)` — leg PG
//! chỉ là **thêm một lượt gọi** trên [`PostgresStore`] với điều kiện máy có PG test:
//!
//! ```text
//! if let Some(pg) = super::pg::open().await {
//!     flow(&*pg).await;
//! }
//! ```
//!
//! # Ràng buộc
//!
//! - **Không nối được** (timeout 2s) ⇒ `eprintln` + trả `None` — máy không cài PG
//!   vẫn `make check` xanh (skip im lặng, đúng tinh thần `#[ignore]` cho test cần
//!   hạ tầng thật).
//! - **Có PG nhưng migration/schema lỗi** ⇒ test FAIL ngay (panic) — đó là bug thật
//!   của schema, không được nuốt.
//! - **Isolation**: mọi test PG cùng dùng một DB, nên mỗi lần `open()` truncate sạch
//!   toàn bộ bảng public (trừ `_sqlx_migrations`) và giữ một khoá toàn cục tới hết
//!   test — hai test song song không xoá dữ liệu của nhau.
//! - URL lấy từ env `BEAN_TEST_PG_URL` để chạy trên máy khác; mặc định trỏ vào
//!   cluster user của Bean (port 5434, DB `bean_test`, trust — không mật khẩu).

// `panic!` ở `open()` là chủ ý (doc comment đầu file): migration/schema hỏng là bug
// thật, test phải chết to thay vì skip im lặng.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::time::Duration;

use bean_llm::Embedder;

use crate::store::PostgresStore;

/// URL mặc định của DB test — cluster user tại `127.0.0.1:5434` (5433 là PG của
/// dịch vụ khác, đừng đụng), DB `bean_test` tạo riêng cho test, auth trust qua TCP.
const DEFAULT_URL: &str = "postgresql://bean@127.0.0.1:5434/bean_test";

/// Tuần tự hoá mọi test PG: cùng một DB vật lý, truncate ở `open()` — không có
/// khoá này, test A truncate đúng lúc test B đang assert là false-fail ngẫu nhiên.
static PG_LOCK: std::sync::OnceLock<Arc<tokio::sync::Mutex<()>>> = std::sync::OnceLock::new();

/// [`PostgresStore`] kèm khoá giữ nguyên tới hết test (guard drop = test xong).
pub(super) struct PgStore {
    store: PostgresStore,
    _guard: tokio::sync::OwnedMutexGuard<()>,
}

impl std::ops::Deref for PgStore {
    type Target = PostgresStore;

    fn deref(&self) -> &PostgresStore {
        &self.store
    }
}

/// Kết nối DB test PG (migrate nếu cần) + truncate sạch. `None` khi máy không có PG.
pub(super) async fn open() -> Option<PgStore> {
    let (pool, guard) = connect_locked().await?;
    truncate_all(&pool).await;
    Some(PgStore {
        store: PostgresStore::new(pool),
        _guard: guard,
    })
}

/// [`open()`] kèm embedder giả — leg test hybrid search pgvector (M34).
pub(super) async fn open_with_embedding(
    embedder: Arc<dyn Embedder>,
    search_history: bool,
) -> Option<PgStore> {
    let (pool, guard) = connect_locked().await?;
    truncate_all(&pool).await;
    Some(PgStore {
        store: PostgresStore::new(pool).with_embedding(embedder, 2048, 4000, search_history),
        _guard: guard,
    })
}

/// Lấy khoá toàn cục rồi kết nối (không truncate — caller quyết định). `None` khi
/// máy không có PG; migrate lỗi thì chết to (schema hỏng là bug thật).
async fn connect_locked() -> Option<(bean_db::DbPool, tokio::sync::OwnedMutexGuard<()>)> {
    // Lấy khoá TRƯỚC khi đụng vào DB: lượt connect/truncate của test này không được
    // xen giữa flow của test khác.
    let guard = PG_LOCK
        .get_or_init(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
        .lock_owned()
        .await;

    let url = std::env::var("BEAN_TEST_PG_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let pool = match tokio::time::timeout(Duration::from_secs(2), bean_db::init_pool(&url)).await {
        Err(_elapsed) => {
            eprintln!("pg-test: bỏ qua leg PostgreSQL (không kết nối được {url} trong 2s)");
            return None;
        }
        Ok(Err(error)) => {
            // PG có mặt nhưng migrate lỗi (vd checksum lệch vì sửa file migration đã
            // áp dụng) — phải chết to rõ ràng thay vì skip: schema hỏng là bug thật.
            panic!("pg-test: DB test PG lỗi migration/schema: {error}");
        }
        Ok(Ok(pool)) => pool,
    };
    Some((pool, guard))
}

/// Xoá mọi bảng public (trừ bảng bookkeeping của sqlx) — isolation giữa các test.
///
/// Danh sách bảng đọc từ `pg_tables` thay vì hardcode: thêm bảng mới ở migration
/// thì isolation tự phủ, không ai phải nhớ sửa test.
async fn truncate_all(pool: &bean_db::DbPool) {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT tablename FROM pg_tables \
         WHERE schemaname = 'public' AND tablename <> '_sqlx_migrations'",
    )
    .fetch_all(pool)
    .await
    .expect("pg-test: liệt kê bảng để truncate");

    if tables.is_empty() {
        return;
    }
    let mut qb = sqlx::QueryBuilder::<sqlx::Postgres>::new("TRUNCATE TABLE ");
    for (index, table) in tables.iter().enumerate() {
        if index > 0 {
            qb.push(", ");
        }
        qb.push(format!("\"{table}\""));
    }
    qb.push(" RESTART IDENTITY CASCADE");
    qb.build()
        .execute(pool)
        .await
        .expect("pg-test: truncate bảng test");
}

#[cfg(test)]
mod smoke {
    // Method gọi trên struct cụ thể cần sub-trait tương ứng trong scope.
    use crate::traits::SessionStore as _;

    /// Test "mồi" cho chính leg PG: có PG thì store phải hoạt động được (tạo/xoá
    /// phiên), không PG thì skip — bắt trường hợp helper tự hỏng (URL sai, truncate
    /// lỗi) thay vì để mọi flow PG lặng lẽ skip vĩnh viễn.
    #[tokio::test]
    async fn pg_leg_is_functional_when_database_present() {
        let Some(pg) = super::open().await else {
            eprintln!("pg-test: không có PG — bỏ qua smoke test");
            return;
        };
        let session = pg.ensure_session("cli", "local", "smoke").await.unwrap();
        assert_eq!(
            session,
            pg.ensure_session("cli", "local", "smoke").await.unwrap()
        );
    }
}

/// Các test riêng cho ngữ nghĩa PostgreSQL không có sẵn flow ở module khác.
#[cfg(test)]
mod postgres_only {
    use std::sync::Arc;
    use std::time::Duration;

    use bean_types::{Message, SessionId, Usage};

    use crate::store::NewScheduledTask;
    // Method gọi trên struct cụ thể cần sub-trait tương ứng trong scope.
    use crate::traits::{McpClientStore, MessageStore as _, SessionStore, TaskStore, UsageStore};

    use super::PostgresStore;
    use super::open;

    /// q_usage_web.rs: một bảng `usage` gộp 3 sổ bằng sentinel — `usage(day)` phải
    /// đọc ĐÚNG hàng ('default','default') (đếm cả by_role/by_model là sai 3 lần)
    /// và `ON CONFLICT` phải cộng dồn (không DO NOTHING làm mất token lần gọi sau).
    #[tokio::test]
    async fn pg_usage_sentinel_separates_and_accumulates() {
        let Some(pg) = open().await else {
            eprintln!("pg-test: không có PG — bỏ qua");
            return;
        };
        let day = "2026-12-01";
        pg.add_usage(
            day,
            Usage {
                input_tokens: 100,
                output_tokens: 50,
            },
        )
        .await
        .unwrap();
        // Gọi lần nữa cùng ngày: cộng dồn, không thay thế.
        pg.add_usage(
            day,
            Usage {
                input_tokens: 10,
                output_tokens: 5,
            },
        )
        .await
        .unwrap();
        pg.add_usage_by_role(
            day,
            "developer",
            Usage {
                input_tokens: 7,
                output_tokens: 3,
            },
        )
        .await
        .unwrap();
        pg.add_usage_by_model(
            day,
            "model-x",
            Usage {
                input_tokens: 5,
                output_tokens: 2,
            },
        )
        .await
        .unwrap();

        let total = pg.usage(day).await.unwrap();
        assert_eq!(
            (total.input_tokens, total.output_tokens),
            (110, 55),
            "sentinel cộng dồn và KHÔNG đếm hàng by_role/by_model"
        );
        let by_role = pg.usage_by_role(day, "developer").await.unwrap();
        assert_eq!((by_role.input_tokens, by_role.output_tokens), (7, 3));
        let by_model = pg.usage_by_model(day, "model-x").await.unwrap();
        assert_eq!((by_model.input_tokens, by_model.output_tokens), (5, 2));
        // Ngày chưa ghi: rỗng, không lỗi.
        assert_eq!(pg.usage("2026-12-02").await.unwrap(), Usage::default());
    }

    /// q_task.rs: vòng đời scheduler — create (last_status phản ánh enabled), due,
    /// claim khoá lạc quan (expected sai ⇒ None), running không claim lại, toggle
    /// disabled→pending, xoá theo phiên.
    #[tokio::test]
    async fn pg_task_lifecycle_and_optimistic_claim() {
        let Some(pg) = open().await else {
            eprintln!("pg-test: không có PG — bỏ qua");
            return;
        };
        let session = pg.ensure_session("web", "u1", "").await.unwrap();
        let task = pg
            .create_task(NewScheduledTask {
                cron: "0 9 * * *".into(),
                prompt: "tóm tắt mỗi sáng".into(),
                session_id: Some(session),
                channel: "web".into(),
                chat_id: "web:admin".into(),
                allowed_tools: vec!["web_fetch".into()],
                next_run: "2026-01-01T09:00:00Z".into(),
                enabled: true,
            })
            .await
            .unwrap();
        assert_eq!(task.last_status, "pending", "task bật khởi tạo là pending");
        assert_eq!(task.allowed_tools, vec!["web_fetch".to_string()]);
        assert!(
            pg.list_tasks()
                .await
                .unwrap()
                .iter()
                .any(|t| t.id == task.id)
        );

        // Đến hạn: enabled + chưa running + next_run <= now.
        let due = pg.due_tasks("2026-01-02T00:00:00Z", 10).await.unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, task.id);

        // Claim đúng expected: chuyển running, đặt last_run_at + next_run mới.
        let claimed = pg
            .claim_task(
                task.id,
                "2026-01-01T09:00:00Z",
                "2026-01-02T09:00:00Z",
                "2026-01-02T00:00:00Z",
                "running",
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(claimed.last_status, "running");
        assert_eq!(claimed.next_run, "2026-01-02T09:00:00Z");
        assert_eq!(claimed.last_run_at.as_deref(), Some("2026-01-02T00:00:00Z"));

        // Claim lần nữa với expected CŨ: khoá lạc quan chặn — None.
        assert!(
            pg.claim_task(task.id, "2026-01-01T09:00:00Z", "x", "y", "running")
                .await
                .unwrap()
                .is_none(),
            "hai worker không được claim đè nhau"
        );
        // Đang running: due_tasks bỏ qua (chặn claim lại giữa chừng).
        assert!(
            pg.due_tasks("2026-01-02T00:00:00Z", 10)
                .await
                .unwrap()
                .is_empty()
        );

        assert!(pg.set_task_status(task.id, "ok").await.unwrap());

        // Tắt: enabled=false + 'disabled'; bật lại: chỉ nhả 'pending' khi đang disabled.
        let toggled = pg.set_task_enabled(task.id, false).await.unwrap().unwrap();
        assert!(!toggled.enabled);
        assert_eq!(toggled.last_status, "disabled");
        let reenabled = pg.set_task_enabled(task.id, true).await.unwrap().unwrap();
        assert!(reenabled.enabled);
        assert_eq!(reenabled.last_status, "pending");

        // Xoá: sai phiên → false; đúng phiên → true; task mất khỏi danh sách.
        assert!(
            !pg.delete_task_for_session(task.id, SessionId::new(session.get() + 999))
                .await
                .unwrap()
        );
        assert!(pg.delete_task_for_session(task.id, session).await.unwrap());
        assert!(pg.list_tasks().await.unwrap().is_empty());
    }

    /// q_mcp.rs (M25): token hash — tra đúng/hết hạn/hash lạ, cấp lại cùng tên xoá
    /// token cũ (không bao giờ hai token cho một client), revoke idempotent.
    #[tokio::test]
    async fn pg_mcp_client_lifecycle() {
        let Some(pg) = open().await else {
            eprintln!("pg-test: không có PG — bỏ qua");
            return;
        };
        let now = "2026-09-27T00:00:00+00:00";
        let hash_a = "a".repeat(64);
        let hash_b = "b".repeat(64);
        assert!(pg.list_mcp_clients().await.unwrap().is_empty());

        pg.create_mcp_client(&hash_a, "cline", "monitor", now, "")
            .await
            .unwrap();
        pg.create_mcp_client(
            &hash_b,
            "ops",
            "finance-readonly",
            now,
            "2030-01-01T00:00:00+00:00",
        )
        .await
        .unwrap();
        let listed = pg.list_mcp_clients().await.unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name, "cline");
        assert!(
            listed[0].expires_at.is_empty(),
            "expires rỗng = không hết hạn"
        );

        let found = pg
            .get_mcp_client(&hash_a, "2026-09-28T00:00:00+00:00")
            .await
            .unwrap();
        assert_eq!(found.unwrap().name, "cline");
        assert!(
            pg.get_mcp_client(&"c".repeat(64), "2026-09-28T00:00:00+00:00")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            pg.get_mcp_client(&hash_b, "2031-01-01T00:00:00+00:00")
                .await
                .unwrap()
                .is_none()
        );

        // Cấp lại cùng tên: token cũ chết ngay, tổng số client không đổi.
        let hash_c = "d".repeat(64);
        pg.create_mcp_client(&hash_c, "cline", "monitor", now, "")
            .await
            .unwrap();
        assert!(
            pg.get_mcp_client(&hash_a, "2026-09-28T00:00:00+00:00")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            pg.get_mcp_client(&hash_c, "2026-09-28T00:00:00+00:00")
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(pg.list_mcp_clients().await.unwrap().len(), 2);

        assert!(pg.delete_mcp_client("cline").await.unwrap());
        assert!(
            !pg.delete_mcp_client("cline").await.unwrap(),
            "revoke idempotent"
        );
        assert_eq!(pg.list_mcp_clients().await.unwrap().len(), 1);
    }

    /// Bền vững qua restart (mục 20, thay thế `sqlite_persists_messages_across_restart`
    /// đã bị xoá ở M33): dữ liệu phải sống khi đóng pool và mở lại — tức là sống qua
    /// khởi động lại tiến trình. PHẢI dùng `bean_db::init_pool` trực tiếp 2 lần, KHÔNG
    /// qua `open()` (nó truncate!). Tự giữ `PG_LOCK` để test khác không truncate giữa
    /// hai lượt mở pool.
    #[tokio::test]
    async fn pg_messages_persist_across_pool_restart() {
        // Không có PG ⇒ skip (giống `open()`, nhưng ở đây không có migration khi lỗi).
        let url =
            std::env::var("BEAN_TEST_PG_URL").unwrap_or_else(|_| super::DEFAULT_URL.to_string());
        if tokio::time::timeout(Duration::from_secs(2), async {
            sqlx::postgres::PgPool::connect(&url).await.is_err()
        })
        .await
        .unwrap_or(true)
        {
            eprintln!("pg-test: không có PG — bỏ qua test bền vững");
            return;
        }

        let guard = super::PG_LOCK
            .get_or_init(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
            .lock_owned()
            .await;

        // Lượt 1: ghi dữ liệu rồi đóng hẳn pool (đóng mọi kết nối vật lý).
        {
            let pool = bean_db::init_pool(&url).await.unwrap();
            let store = PostgresStore::new(pool);
            let session = store.ensure_session("cli", "persist-pg", "").await.unwrap();
            store
                .append(session, Message::user("nhớ giúp tôi việc này"))
                .await
                .unwrap();
        }

        // Lượt 2: pool mới hoàn toàn — Router yêu cầu ánh xạ (channel, chat_id) →
        // session và toàn bộ lịch sử phải sống qua khởi động lại tiến trình.
        {
            let pool = bean_db::init_pool(&url).await.unwrap();
            let store = PostgresStore::new(pool);
            let session = store.ensure_session("cli", "persist-pg", "").await.unwrap();
            let history = store.history(session, None, 10).await.unwrap();
            assert_eq!(history.len(), 1, "message phải sống qua khởi động lại pool");
            assert_eq!(history[0].text.as_deref(), Some("nhớ giúp tôi việc này"));
        }

        // Dọn sạch để test PG khác không thấy rác (đang giữ PG_LOCK nên an toàn).
        let pool = bean_db::init_pool(&url).await.unwrap();
        sqlx::query("DELETE FROM sessions WHERE chat_id = 'persist-pg'")
            .execute(&pool)
            .await
            .unwrap();
        drop(guard);
    }
}

/// Hybrid search pgvector (M34) — cần cluster có extension `vector` (cột `embedding`
/// do migration tạo khi pgvector sẵn sàng). Thiếu pgvector ⇒ skip im lặng, giống leg
/// không có PG.
#[cfg(test)]
mod hybrid {
    use std::sync::Arc;
    use std::time::Duration;

    use async_trait::async_trait;
    use bean_llm::{EmbedKind, Embedder, LlmError};
    use bean_types::SessionId;

    // Method gọi trên struct cụ thể cần sub-trait tương ứng trong scope.
    use crate::traits::{MemoryStore as _, MessageStore as _, SessionStore as _};

    use super::{open, open_with_embedding};

    const DIMS: u32 = 2048;

    /// Embedder giả deterministic: mỗi token băm vào một bucket của vector 2048 chiều.
    /// Cùng text ⇒ cùng vector; chia sẻ token ⇒ cosine cao hơn — đủ để xếp hạng ngữ
    /// nghĩa trong test mà không gọi mạng. `fail = true` giả lập provider chết.
    struct FakeEmbedder {
        fail: bool,
    }

    #[async_trait]
    impl Embedder for FakeEmbedder {
        fn dimensions(&self) -> u32 {
            DIMS
        }

        async fn embed(
            &self,
            _kind: EmbedKind,
            texts: &[String],
        ) -> Result<Vec<Vec<f32>>, LlmError> {
            if self.fail {
                return Err(LlmError::HttpStatus {
                    status: 500,
                    body: "fake embedder sập".into(),
                });
            }
            Ok(texts
                .iter()
                .map(|text| {
                    let mut vector = vec![0.0_f32; DIMS as usize];
                    for token in text.split_whitespace() {
                        let mut hash: u64 = 5_381;
                        for byte in token.bytes() {
                            hash = hash.wrapping_mul(33).wrapping_add(u64::from(byte));
                        }
                        vector[(hash % u64::from(DIMS)) as usize] += 1.0;
                    }
                    vector
                })
                .collect())
        }
    }

    /// Cột `embedding` có trên DB test không? (pgvector chưa cài ⇒ skip vector test).
    /// Không có PG ⇒ `false` (skip) — phải bọc timeout như `connect_locked()`: connect
    /// trần là sqlx retry tới 30s rồi `PoolTimedOut` panic, làm đỏ CI runner không PG.
    async fn embedding_columns_present() -> bool {
        let url =
            std::env::var("BEAN_TEST_PG_URL").unwrap_or_else(|_| super::DEFAULT_URL.to_string());
        let probe = tokio::time::timeout(Duration::from_secs(2), sqlx::PgPool::connect(&url)).await;
        let Ok(Ok(pool)) = probe else {
            eprintln!("pg-test: không có PG — bỏ qua kiểm tra cột embedding");
            return false;
        };
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM information_schema.columns \
                 WHERE table_name = 'messages' AND column_name = 'embedding') \
             AND EXISTS(SELECT 1 FROM information_schema.columns \
                 WHERE table_name = 'memories' AND column_name = 'embedding')",
        )
        .fetch_one(&pool)
        .await
        .unwrap_or(false)
    }

    /// Test quyết định cho đường vector: FTS xếp theo `created_at DESC` (không có
    /// điểm liên quan), vector xếp theo cosine. Ghi nhớ CŨ khớp ngữ nghĩa nhiều hơn
    /// ghi nhớ MỚI — FTS thuần trả ghi nhớ mới trước, hybrid phải trả ghi nhớ cũ
    /// trước. Assert "cũ trước" chứng minh cosine thật sự tham gia xếp hạng.
    #[tokio::test]
    async fn hybrid_search_ranks_by_semantics_beyond_fts_recency() {
        let Some(pg) = open_with_embedding(Arc::new(FakeEmbedder { fail: false }), false).await
        else {
            eprintln!("pg-test: không có PG — bỏ qua");
            return;
        };
        if !embedding_columns_present().await {
            eprintln!("pg-test: thiếu cột embedding (pgvector chưa cài) — bỏ qua");
            return;
        }

        // CŨ trước: khớp 3/3 token của truy vấn.
        pg.memory_save("postgres pgvector chỉ mục", "dev")
            .await
            .unwrap();
        // MỚI sau: chỉ khớp 1/3 token — FTS thuần sẽ xếp nó TRƯỚC (created_at DESC).
        pg.memory_save("postgres cơ bản", "dev").await.unwrap();

        let hits = pg
            .memory_search("postgres pgvector chỉ mục", None)
            .await
            .unwrap();
        assert!(hits.len() >= 2, "phải thấy cả hai ghi nhớ");
        assert!(
            hits[0].text.contains("pgvector"),
            "hybrid phải xếp ghi nhớ khớp ngữ nghĩa nhiều hơn lên đầu, lấy được: {:?}",
            hits.iter()
                .map(|hit| (hit.text.as_str(), hit.score))
                .collect::<Vec<_>>()
        );
    }

    /// D31.3 — best-effort: embedder sập không được làm hỏng `memory_save`; search
    /// quay về FTS thuần với điểm 1.0 (hợp đồng M33).
    #[tokio::test]
    async fn broken_embedder_falls_back_to_fts() {
        let Some(pg) = open_with_embedding(Arc::new(FakeEmbedder { fail: true }), false).await
        else {
            eprintln!("pg-test: không có PG — bỏ qua");
            return;
        };
        pg.memory_save("học rust mỗi tối", "học").await.unwrap();
        let hits = pg.memory_search("rust", None).await.unwrap();
        assert_eq!(hits.len(), 1, "FTS vẫn phải tìm thấy");
        assert_eq!(hits[0].score, 1.0, "FTS-only khi vector lỗi phải giữ 1.0");
    }

    /// K5 — `search_history = true`: truy vấn vector trên `messages` phải loại mọi
    /// tin của lượt đang chạy (seq > seq của user cuối), tránh nhiễu hỏi-lại-vừa-ghi.
    #[tokio::test]
    async fn search_history_excludes_current_run_messages() {
        let Some(pg) = open_with_embedding(Arc::new(FakeEmbedder { fail: false }), true).await
        else {
            eprintln!("pg-test: không có PG — bỏ qua");
            return;
        };
        if !embedding_columns_present().await {
            eprintln!("pg-test: thiếu cột embedding (pgvector chưa cài) — bỏ qua");
            return;
        }

        let session = pg.ensure_session("cli", "k5-test", "").await.unwrap();
        pg.append(
            session,
            bean_types::Message::user("kể tôi nghe về postgres tổng quan"),
        )
        .await
        .unwrap();
        pg.append(
            session,
            bean_types::Message::assistant(
                Some("postgres là hệ quản trị cơ sở dữ liệu".into()),
                Vec::new(),
            ),
        )
        .await
        .unwrap();
        pg.append(
            session,
            bean_types::Message::user("cho tôi chi tiết hơn về postgres đi"),
        )
        .await
        .unwrap();
        // Tin của lượt đang chạy (assistant trả lời SAU user cuối) — phải bị loại.
        pg.append(
            session,
            bean_types::Message::assistant(
                Some("chi tiết sâu về pgvector chỉ mục HNSW".into()),
                Vec::new(),
            ),
        )
        .await
        .unwrap();

        // Nhúng message chạy fire-and-forget (spawn) — chờ cả 4 tin có vector trước
        // khi assert, tránh race "chưa nhúng xong" ra kết quả dương giả.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let hits = pg.memory_search("postgres", None).await.unwrap();
            let in_flight_found = hits.iter().any(|hit| hit.text.contains("HNSW"));
            if in_flight_found || tokio::time::Instant::now() >= deadline {
                assert!(
                    in_flight_found,
                    "embedding fire-and-forget không xong trong 5s — bản thân spawn đã lỗi"
                );
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        // Cùng truy vấn, loại lượt đang chạy: tin HNSW phải biến mất, tin cũ còn.
        let hits = pg
            .memory_search("postgres", Some(SessionId::new(session.get())))
            .await
            .unwrap();
        assert!(
            !hits.iter().any(|hit| hit.text.contains("HNSW")),
            "tin của lượt đang chạy phải bị loại (K5)"
        );
        assert!(
            hits.iter().any(|hit| hit.text.contains("tổng quan")),
            "tin của lượt trước vẫn phải được tìm thấy"
        );
        assert!(hits.iter().all(|hit| matches!(
            hit.source,
            crate::store::MemorySource::Message { session_id } if session_id == session.get()
        )));
    }

    /// Cột `embedding` chưa có (pgvector thiếu) mà embedder vẫn bật: mọi đường vector
    /// phải tắt im lặng (probe), save/search không lỗi.
    #[tokio::test]
    async fn embedder_without_pgvector_column_degrades_silently() {
        if embedding_columns_present().await {
            eprintln!("pg-test: pgvector đã cài — trường hợp này không tái hiện được");
            return;
        }
        let Some(pg) = open_with_embedding(Arc::new(FakeEmbedder { fail: false }), false).await
        else {
            eprintln!("pg-test: không có PG — bỏ qua");
            return;
        };
        pg.memory_save("ghi nhớ không có pgvector", "")
            .await
            .unwrap();
        let hits = pg.memory_search("ghi nhớ", None).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].score, 1.0, "probe tắt ⇒ FTS thuần");
    }

    /// `PostgresStore::new` không embedder: hành vi M33 nguyên vẹn (test hợp đồng
    /// nguồn sự thật cho mọi leg khác đang chạy không embedder).
    #[tokio::test]
    async fn store_without_embedder_keeps_m33_behavior() {
        let Some(pg) = open().await else {
            eprintln!("pg-test: không có PG — bỏ qua");
            return;
        };
        pg.memory_save("m33 contract", "").await.unwrap();
        let hits = pg.memory_search("contract", None).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].score, 1.0);
        assert!(matches!(
            hits[0].source,
            crate::store::MemorySource::Memories
        ));
    }
}
