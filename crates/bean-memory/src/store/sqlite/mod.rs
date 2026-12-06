//! [`SqliteStore`] — bản cài đặt SQLite + FTS5 (M5), bền vững qua khởi động lại.
//!
//! # Vì sao là thư mục
//!
//! Trước đây phần này nằm chung với toàn bộ tầng bộ nhớ trong một file ~4900 dòng.
//! Nay tách theo **nhóm nghiệp vụ**, và điểm cắt quan trọng nhất là ranh giới
//! **sync ⇄ async**:
//!
//! ```text
//! sqlite/
//! ├─ mod.rs          SqliteStore + impl Store (đẩy lệnh qua kênh)
//! ├─ schema.rs       SCHEMA_SQL / PRAGMA_SQL
//! ├─ command.rs      enum DbCommand — 51 lệnh + kênh trả lời
//! ├─ worker.rs       worker_loop + dispatch (chạm connection)
//! ├─ migration.rs    pragma, migration, tiện ích chung
//! ├─ q_fts_sanitize.rs  làm sạch query FTS trước khi đưa vào `MATCH` (K9)
//! └─ q_*.rs          truy vấn SQL, mỗi file một nhóm nghiệp vụ
//! ```
//!
//! # Bất biến then chốt
//!
//! `rusqlite` là API **blocking** (agents.md mục 22.8), nên **không** được gọi trực
//! tiếp trong async runtime. Mọi truy cập đi qua `DbCommand` tới **hai** thread worker
//! (K4): writer giữ connection ghi, reader giữ connection chỉ đọc (`query_only`) —
//! WAL cho phép hai phía chạy song song. Đó là lý do `impl_store.rs` ở đây mỗi method
//! chỉ "đóng gói lệnh rồi `.await`" — phần thật nằm ở `q_*.rs`, và đó là lý do **không được** chuyển bất kỳ
//! hàm nào trong `q_*.rs` thành `async`.

mod command;
mod impl_store;
mod inner;
pub(crate) mod migration;
// `pub(crate)`: validator + trần ký tự của q_bw là nguồn chân lý chung, bản
// in-memory (`memory.rs`) phải dùng lại để hai store không lệch ngữ nghĩa.
pub(crate) mod q_bw;
mod q_bw_note;
mod q_bw_project;
mod q_bw_task;
mod q_confirm;
mod q_fts_sanitize;
mod q_history_search;
mod q_mcp;
mod q_memory_outbox;
mod q_message;
mod q_push;
mod q_session;
mod q_task;
mod q_tool;
mod q_usage_web;
pub(crate) mod repair; // INTERRUPTED_NOTE dùng chung cho bản PG (postgres/q_repair.rs)
pub(crate) mod schema;
mod worker;

pub use inner::SqliteStore;
pub use repair::repair_interrupted_runs;

// ---------------------------------------------------------------------------
// Truy vấn SQL — mỗi file một nhóm nghiệp vụ (xem `q_*.rs`)
// ---------------------------------------------------------------------------
