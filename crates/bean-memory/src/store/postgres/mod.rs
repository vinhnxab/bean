//! [`PostgresStore`] — bản cài đặt PostgreSQL + sqlx (M32), async thuần.
//!
//! # Vì sao là thư mục
//!
//! Cắt theo **nhóm nghiệp vụ** (mỗi file `q_*.rs` một bảng/nhóm bảng) để mỗi nhóm
//! có ranh giới đọc riêng:
//!
//! ```text
//! postgres/
//! ├─ mod.rs             PostgresStore (pool) + trait Store (compact)
//! ├─ q_session.rs       phiên, summary, danh sách phiên
//! ├─ q_message.rs       tin nhắn, lịch sử phân trang
//! ├─ q_message_history.rs lịch sử cho model (context/compaction), strip ảnh cũ
//! ├─ q_message_embedding.rs nhúng message fire-and-forget (M34, D31.3)
//! ├─ q_memory.rs        ghi nhớ dài hạn + FTS (plainto_tsquery)
//! ├─ q_memory_hybrid.rs đường vector M34: truy vấn cosine pgvector
//! ├─ q_memory_merge.rs  chính sách gộp điểm FTS + vector, chuẩn hoá per-source
//! ├─ q_task.rs          tác vụ định kỳ: tạo/claim/trạng thái
//! ├─ q_bw.rs            bean world: facade + helper (trait impl delegation)
//! │  ├─ q_bw_project.rs   projects: liệt kê/tạo/đổi trạng thái
//! │  ├─ q_bw_task.rs      tasks: lọc/tạo/cập nhật/xoá/mở
//! │  └─ q_bw_note.rs      notes: thêm/liệt kê theo task
//! ├─ q_usage_web.rs     usage token + web sessions
//! ├─ q_outbox.rs        hộp thư đi (retry chủ động)
//! ├─ q_mcp.rs           identity MCP client
//! ├─ q_tool.rs          override bật/tắt tool
//! ├─ q_project_allow.rs cho phép tool theo project
//! ├─ q_push.rs          web push subscription
//! ├─ q_social.rs        sổ tài khoản mạng xã hội (M37)
//! ├─ q_social_post.rs   hàng đợi bài đăng MXH (M37 Phase 3)
//! ├─ q_crm.rs           sổ CRM: liên hệ + lượt tiếp xúc (M43)
//! ├─ q_finance.rs       sổ kế toán (M41): facade impl FinanceStore
//! │  ├─ q_finance_accounts.rs  danh mục, kỳ, tỷ giá
//! │  ├─ q_finance_entries.rs   bút toán nháp/posted
//! │  ├─ q_finance_invoices.rs  hóa đơn đầu vào/đầu ra
//! │  ├─ q_finance_reports.rs   cân đối, lãi/lỗ, ngân sách
//! │  └─ q_finance_rows.rs      map hàng → kiểu domain
//! └─ q_confirm.rs       log xác nhận
//! ```
//!
//! sqlx là async nên mỗi `q_*.rs` cài thẳng trait, không cần lớp `command`/`worker`
//! trung gian. Schema/migration nằm ở `crates/bean-db/migrations/` (`sqlx::migrate!`).
//!
//! # Embedding (M34)
//!
//! [`PostgresStore`] có thể mang [`Embedder`] (DIP — trait của `bean-llm`, fake được
//! trong test). Embedder là **best-effort tuyệt đối**: lỗi sinh vector (provider lỗi,
//! thiếu key, cột chưa có vì migration chưa chạy) chỉ log warn — ghi nhớ/tin nhắn vẫn
//! lưu với embedding NULL, search tự quay về FTS thuần (D31.3).

mod q_bw;
mod q_bw_note;
mod q_bw_project;
mod q_bw_task;
mod q_confirm;
mod q_crm;
mod q_finance;
mod q_finance_accounts;
mod q_finance_entries;
mod q_finance_invoices;
mod q_finance_reports;
mod q_finance_rows;
mod q_legal;
mod q_mcp;
mod q_memory;
mod q_memory_hybrid;
mod q_memory_merge;
mod q_message;
mod q_message_embedding;
mod q_message_history;
mod q_outbox;
mod q_project_allow;
mod q_push;
mod q_repair;
mod q_session;
mod q_social;
mod q_social_post;
mod q_social_rows;
mod q_task;
mod q_tool;
mod q_usage_web;

use std::sync::Arc;

use async_trait::async_trait;
use bean_db::DbPool;
use bean_llm::{EmbedKind, Embedder, LlmProvider};
use bean_types::{Config, SessionId};
use tokio::sync::OnceCell;

use crate::store::StoreError;
use crate::store::compaction::compact_via;

pub use q_repair::repair_interrupted_runs;

/// Bản cài đặt PostgreSQL của trait [`crate::store::Store`].
pub struct PostgresStore {
    pool: DbPool,
    /// Embedder cho hybrid search (M34). `None` ⇒ mọi đường vector tắt, hành vi
    /// FTS thuần như M33.
    embedder: Option<Arc<dyn Embedder>>,
    /// Số chiều vector embedder trả về (khớp cột DB) — dùng khi dựng vector text.
    embedding_dims: u32,
    /// Trần ký tự text đưa vào embedder (cắt ranh giới UTF-8).
    embedding_max_chars: usize,
    /// Nhúng và tìm cả lịch sử `messages` (`[embedding].search_history`) — mặc định
    /// tắt theo bài học K5: lịch sử vừa ghi thường chiếm top kết quả gây nhiễu.
    search_history: bool,
    /// Probe cột `embedding` (migration có thể không tạo cột khi cluster thiếu
    /// pgvector — D31.3). Chạy đúng một lần, kết quả cache cho tới khi restart.
    vector_ready: OnceCell<bool>,
}

impl PostgresStore {
    pub fn new(pool: DbPool) -> Self {
        Self {
            pool,
            embedder: None,
            embedding_dims: 0,
            embedding_max_chars: 0,
            search_history: false,
            vector_ready: OnceCell::new(),
        }
    }

    /// Bật hybrid search: inject embedder + cấu hình cắt text (M34).
    /// `search_history` nhúng và tìm cả lịch sử `messages` (mặc định tắt, K5).
    #[must_use]
    pub fn with_embedding(
        mut self,
        embedder: Arc<dyn Embedder>,
        dimensions: u32,
        max_text_chars: usize,
        search_history: bool,
    ) -> Self {
        self.embedder = Some(embedder);
        self.embedding_dims = dimensions;
        self.embedding_max_chars = max_text_chars;
        self.search_history = search_history;
        self
    }

    /// Cột `embedding` có sẵn trên cả `messages` lẫn `memories`? (probe một lần)
    pub(super) async fn vector_ready(&self) -> bool {
        if self.embedder.is_none() {
            return false;
        }
        let pool = self.pool.clone();
        *self
            .vector_ready
            .get_or_init(move || async move { probe_vector_columns(&pool).await })
            .await
    }

    /// Nhúng best-effort: `None` khi tắt / cột chưa có / provider lỗi (đã log warn).
    /// Text được cắt [`Self::embedding_max_chars`] ký tự tại ranh giới UTF-8.
    pub(super) async fn embed_texts(
        &self,
        kind: EmbedKind,
        texts: &[&str],
    ) -> Option<Vec<Vec<f32>>> {
        let embedder = self.embedder.as_ref()?;
        let cut: Vec<String> = texts
            .iter()
            .map(|text| crate::store::shared::truncate_chars(text, self.embedding_max_chars))
            .collect();
        match embedder.embed(kind, &cut).await {
            // Sai số chiều so với cấu hình (provider trả khác model định nghĩa) —
            // cast `::vector` vào cột `vector(N)` sẽ lỗi lúc INSERT và làm hỏng cả
            // `memory_save` nếu cứ dùng; coi như provider lỗi, quay về FTS (D31.3).
            Ok(vectors)
                if vectors
                    .iter()
                    .all(|v| v.len() as u32 == self.embedding_dims) =>
            {
                Some(vectors)
            }
            Ok(_) => {
                tracing::warn!(
                    expected = self.embedding_dims,
                    "embedding trả sai số chiều — best-effort bỏ qua (D31.3)"
                );
                None
            }
            Err(error) => {
                tracing::warn!(%error, "nhúng embedding lỗi — best-effort bỏ qua (D31.3)");
                None
            }
        }
    }

    /// Vector dạng text `'[a,b,…]'` để bind kèm cast `::vector` trong SQL — không cần
    /// crate `pgvector` (sqlx bind String + cast tường minh, đủ cho 2048 chiều).
    pub(super) fn vector_text(&self, vector: &[f32]) -> String {
        debug_assert_eq!(vector.len() as u32, self.embedding_dims);
        let parts: Vec<String> = vector.iter().map(|v| format!("{v}")).collect();
        format!("[{}]", parts.join(","))
    }
}

/// Probe cả hai cột `embedding` (migration `20261207_pgvector_hybrid_search.sql`
/// chỉ tạo khi cluster có pgvector). Thiếu cột nào cũng coi như tắt — một nguồn
/// sự thật, không dựa vào bắt lỗi runtime.
async fn probe_vector_columns(pool: &DbPool) -> bool {
    match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM information_schema.columns \
             WHERE table_name = 'messages' AND column_name = 'embedding') \
         AND EXISTS(SELECT 1 FROM information_schema.columns \
             WHERE table_name = 'memories' AND column_name = 'embedding')",
    )
    .fetch_one(pool)
    .await
    {
        Ok(ready) => {
            if !ready {
                tracing::info!(
                    "cột embedding chưa có (pgvector chưa cài?) — hybrid search tắt, FTS thuần"
                );
            }
            ready
        }
        Err(error) => {
            tracing::warn!(%error, "không probe được cột embedding — hybrid search tắt");
            false
        }
    }
}

#[async_trait]
impl crate::store::Store for PostgresStore {
    // Quy trình nén (đo ngân sách → ranh giới an toàn → tóm tắt → xoá) dùng chung
    // `compact_via` qua trait — đúng cách MemoryStore đã làm; bản cài
    // đặt chỉ cung cấp `list_messages`/`summary`/`save_summary`/`delete_before`.
    async fn compact(
        &self,
        session: SessionId,
        llm: &dyn LlmProvider,
        config: &Config,
    ) -> Result<(), StoreError> {
        let store: &dyn crate::store::Store = self;
        compact_via(store, session, llm, config).await
    }
}
