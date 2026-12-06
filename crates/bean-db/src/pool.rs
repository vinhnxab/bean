use sqlx::postgres::PgPool;

/// Wrapper để dễ swap implementation sau.
pub type DbPool = PgPool;
