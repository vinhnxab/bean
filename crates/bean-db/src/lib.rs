#![forbid(unsafe_code)]

//! # bean-db
//!
//! PostgreSQL connection pool, migrations, schema management.
//!
//! M32: Chuyển từ SQLite sang PostgreSQL + pgvector để tận dụng:
//! - Embedding vector search (HNSW index, semantic search)
//! - JSON/JSONB lưu metadata linh hoạt
//! - Full-text search nâng cao
//! - Scalability (replication, backup)

pub mod error;
pub mod pool;

pub use error::{DbError, DbResult};
pub use pool::DbPool;

use sqlx::postgres::PgPoolOptions;
use std::time::Duration;

/// Khởi tạo pool từ database URL.
/// Connection string format: `postgresql://user:password@localhost:5432/bean`
/// Hoặc dùng environment variable `DATABASE_URL`.
pub async fn init_pool(database_url: &str) -> DbResult<DbPool> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(30))
        .connect(database_url)
        .await?;

    // Chạy migrations
    run_migrations(&pool).await?;

    Ok(pool)
}

/// Chạy SQL migrations từ `migrations/` directory.
/// Nếu running từ binary, cần include migrations resource lúc compile.
/// Hiện tại: migrations nằm ở `crates/bean-db/migrations/`.
async fn run_migrations(pool: &DbPool) -> DbResult<()> {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await?;

    Ok(())
}
