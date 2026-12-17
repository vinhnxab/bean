//! Sổ hồ sơ pháp lý (M42) — `impl LegalStore for PostgresStore`, bảng
//! `legal_documents` (migration `20261217000002_legal_documents.sql`).
//!
//! Ngữ nghĩa phải **khớp bản in-memory** (`memory_legal.rs`): mọi validate đi
//! qua [`crate::store::legal_rules`] — một nguồn chân lý cho cả hai bản; hợp
//! đồng này được test contract trong `tests/legal.rs` canh. Domain nhỏ (bảng
//! một, 4 hàm) nên gom một file — vẫn dưới trần 300 dòng của test kiến trúc.

use bean_db::DbPool;
use sqlx::Row;

use super::PostgresStore;

use crate::store::legal_rules::{
    COUNTERPARTY_MAX, NOTES_MAX, NUMBER_MAX, TITLE_MAX, validate_date_order, validate_file_path,
    validate_optional_date, validate_text,
};
use crate::store::shared::now_rfc3339;
use crate::store::types::{
    LegalDocKind, LegalDocStatus, LegalDocument, NewLegalDocument, StoreError,
};
use crate::traits::traits::LegalStore;

#[async_trait::async_trait]
impl LegalStore for PostgresStore {
    async fn list_legal_documents(
        &self,
        kind: Option<LegalDocKind>,
        status: Option<LegalDocStatus>,
        limit: u32,
    ) -> Result<Vec<LegalDocument>, StoreError> {
        list_legal_documents(&self.pool, kind, status, limit).await
    }

    async fn create_legal_document(
        &self,
        doc: &NewLegalDocument,
        created_by: &str,
    ) -> Result<LegalDocument, StoreError> {
        create_legal_document(&self.pool, doc, created_by).await
    }

    async fn approve_legal_document(&self, id: i64, approved_by: &str) -> Result<bool, StoreError> {
        approve_legal_document(&self.pool, id, approved_by).await
    }

    async fn set_legal_document_status(
        &self,
        id: i64,
        status: LegalDocStatus,
    ) -> Result<bool, StoreError> {
        set_legal_document_status(&self.pool, id, status).await
    }
}

/// Map một hàng `legal_documents` sang kiểu domain; giá trị enum lạ là lỗi —
/// dữ liệu lạ phải lộ ra thay vì bị im lặng quy về `other`.
fn document_from_row(row: &sqlx::postgres::PgRow) -> Result<LegalDocument, StoreError> {
    Ok(LegalDocument {
        id: row.try_get::<i64, _>("id")?,
        kind: LegalDocKind::parse(&row.try_get::<String, _>("kind")?)?,
        title: row.try_get("title")?,
        number: row.try_get("number")?,
        counterparty: row.try_get("counterparty")?,
        signed_date: row.try_get("signed_date")?,
        effective_date: row.try_get("effective_date")?,
        expiry_date: row.try_get("expiry_date")?,
        status: LegalDocStatus::parse(&row.try_get::<String, _>("status")?)?,
        file_path: row.try_get("file_path")?,
        notes: row.try_get("notes")?,
        created_by: row.try_get("created_by")?,
        approved_by: row.try_get("approved_by")?,
        approved_at: row.try_get("approved_at")?,
        created_at: row.try_get("created_at")?,
    })
}

async fn list_legal_documents(
    pool: &DbPool,
    kind: Option<LegalDocKind>,
    status: Option<LegalDocStatus>,
    limit: u32,
) -> Result<Vec<LegalDocument>, StoreError> {
    let rows = sqlx::query(
        "SELECT id, kind, title, number, counterparty, signed_date, effective_date, \
         expiry_date, status, file_path, notes, created_by, approved_by, approved_at, created_at \
         FROM legal_documents \
         WHERE ($1::text IS NULL OR kind = $1) AND ($2::text IS NULL OR status = $2) \
         ORDER BY id LIMIT $3",
    )
    .bind(kind.map(|k| k.as_str()))
    .bind(status.map(|s| s.as_str()))
    .bind(i32::try_from(limit).unwrap_or(i32::MAX))
    .fetch_all(pool)
    .await?;
    rows.iter().map(document_from_row).collect()
}

async fn create_legal_document(
    pool: &DbPool,
    doc: &NewLegalDocument,
    created_by: &str,
) -> Result<LegalDocument, StoreError> {
    // Validate giống bản memory — cùng luật, cùng thông điệp (legal_rules là
    // `pub(super)` nên postgres/ dùng trực tiếp: một nguồn chân lý).
    let title = validate_text(&doc.title, "tên văn bản", TITLE_MAX, true)?;
    let number = validate_text(&doc.number, "số văn bản", NUMBER_MAX, false)?;
    let counterparty = validate_text(&doc.counterparty, "bên thứ hai", COUNTERPARTY_MAX, false)?;
    let signed_date = validate_optional_date(&doc.signed_date, "ngày ký")?;
    let effective_date = validate_optional_date(&doc.effective_date, "ngày hiệu lực")?;
    let expiry_date = validate_optional_date(&doc.expiry_date, "ngày hết hạn")?;
    validate_date_order(&effective_date, &expiry_date)?;
    let file_path = validate_file_path(&doc.file_path)?;
    let notes = validate_text(&doc.notes, "ghi chú", NOTES_MAX, false)?;
    let row = sqlx::query(
        "INSERT INTO legal_documents \
         (kind, title, number, counterparty, signed_date, effective_date, expiry_date, \
          status, file_path, notes, created_by, approved_by, approved_at, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'draft', $8, $9, $10, '', '', $11) RETURNING id",
    )
    .bind(doc.kind.as_str())
    .bind(&title)
    .bind(&number)
    .bind(&counterparty)
    .bind(&signed_date)
    .bind(&effective_date)
    .bind(&expiry_date)
    .bind(&file_path)
    .bind(&notes)
    .bind(created_by)
    .bind(now_rfc3339())
    .fetch_one(pool)
    .await?;
    Ok(LegalDocument {
        id: row.try_get(0)?,
        kind: doc.kind,
        title,
        number,
        counterparty,
        signed_date,
        effective_date,
        expiry_date,
        status: LegalDocStatus::Draft,
        file_path,
        notes,
        created_by: created_by.to_string(),
        approved_by: String::new(),
        approved_at: String::new(),
        created_at: now_rfc3339(),
    })
}

async fn approve_legal_document(
    pool: &DbPool,
    id: i64,
    approved_by: &str,
) -> Result<bool, StoreError> {
    let result = sqlx::query(
        "UPDATE legal_documents \
         SET status = 'active', approved_by = $2, approved_at = $3 \
         WHERE id = $1 AND status = 'draft'",
    )
    .bind(id)
    .bind(approved_by)
    .bind(now_rfc3339())
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

async fn set_legal_document_status(
    pool: &DbPool,
    id: i64,
    status: LegalDocStatus,
) -> Result<bool, StoreError> {
    // Chỉ đánh dấu kết trên hồ sơ ĐANG hiệu lực — khớp thông điệp bản memory.
    let target = match status {
        LegalDocStatus::Expired => "expired",
        LegalDocStatus::Terminated => "terminated",
        other => {
            return Err(StoreError::Validation(format!(
                "chỉ đánh dấu được `expired` hoặc `terminated` — không quay ngược vòng đời (nhận `{}`)",
                other.as_str()
            )));
        }
    };
    let existing: Option<String> =
        sqlx::query_scalar("SELECT status FROM legal_documents WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    let Some(existing) = existing else {
        return Ok(false);
    };
    if existing != "active" {
        return Err(StoreError::Validation(format!(
            "hồ sơ #{id} đang ở trạng thái `{existing}` — chỉ hồ sơ đang hiệu lực mới đánh dấu được hết hạn/chấm dứt"
        )));
    }
    let result = sqlx::query("UPDATE legal_documents SET status = $2 WHERE id = $1")
        .bind(id)
        .bind(target)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}
