//! `LegalStore` của [`MemoryStore`] — sổ hồ sơ pháp lý M42, tách khỏi
//! `memory.rs` cùng mẫu với `memory_finance.rs`.
//!
//! Ngữ nghĩa phải **khớp bản PostgreSQL** (`postgres/q_legal.rs`): mọi validate
//! đi qua [`super::legal_rules`] (một nguồn chân lý cho cả hai bản); test
//! contract trong `tests/legal.rs` canh cả hai bản.

use super::legal_rules::{
    COUNTERPARTY_MAX, NOTES_MAX, NUMBER_MAX, TITLE_MAX, validate_date_order, validate_file_path,
    validate_optional_date, validate_text,
};
use super::memory::MemoryStore;
use super::shared::now_rfc3339;
use super::types::{LegalDocKind, LegalDocStatus, LegalDocument, NewLegalDocument, StoreError};
use crate::traits::traits::LegalStore;

impl MemoryStore {
    /// Validate một hồ sơ mới rồi trả dữ liệu đã chuẩn hoá (trim, đường dẫn
    /// normalize) — dùng chung bởi `create_legal_document`.
    fn validate_new_legal_document(doc: &NewLegalDocument) -> Result<NormalizedDoc, StoreError> {
        let title = validate_text(&doc.title, "tên văn bản", TITLE_MAX, true)?;
        let number = validate_text(&doc.number, "số văn bản", NUMBER_MAX, false)?;
        let counterparty =
            validate_text(&doc.counterparty, "bên thứ hai", COUNTERPARTY_MAX, false)?;
        let signed_date = validate_optional_date(&doc.signed_date, "ngày ký")?;
        let effective_date = validate_optional_date(&doc.effective_date, "ngày hiệu lực")?;
        let expiry_date = validate_optional_date(&doc.expiry_date, "ngày hết hạn")?;
        validate_date_order(&effective_date, &expiry_date)?;
        let file_path = validate_file_path(&doc.file_path)?;
        let notes = validate_text(&doc.notes, "ghi chú", NOTES_MAX, false)?;
        Ok(NormalizedDoc {
            kind: doc.kind,
            title,
            number,
            counterparty,
            signed_date,
            effective_date,
            expiry_date,
            file_path,
            notes,
        })
    }
}

/// Hồ sơ đã qua validate, sẵn sàng ghi vào sổ.
struct NormalizedDoc {
    kind: LegalDocKind,
    title: String,
    number: String,
    counterparty: String,
    signed_date: String,
    effective_date: String,
    expiry_date: String,
    file_path: String,
    notes: String,
}

#[async_trait::async_trait]
impl LegalStore for MemoryStore {
    async fn list_legal_documents(
        &self,
        kind: Option<LegalDocKind>,
        status: Option<LegalDocStatus>,
        limit: u32,
    ) -> Result<Vec<LegalDocument>, StoreError> {
        let docs = self.legal_documents.read().await;
        let take = usize::try_from(limit).unwrap_or(usize::MAX);
        Ok(docs
            .values()
            .filter(|doc| kind.is_none_or(|want| doc.kind == want))
            .filter(|doc| status.is_none_or(|want| doc.status == want))
            .take(take)
            .cloned()
            .collect())
    }

    async fn create_legal_document(
        &self,
        doc: &NewLegalDocument,
        created_by: &str,
    ) -> Result<LegalDocument, StoreError> {
        let normalized = Self::validate_new_legal_document(doc)?;
        let kind = normalized.kind;
        let mut docs = self.legal_documents.write().await;
        let mut next = self.next_legal_document_id.write().await;
        let id = i64::try_from(*next).unwrap_or(i64::MAX);
        *next = next.saturating_add(1);
        drop(next);
        let record = LegalDocument {
            id,
            kind,
            title: normalized.title,
            number: normalized.number,
            counterparty: normalized.counterparty,
            signed_date: normalized.signed_date,
            effective_date: normalized.effective_date,
            expiry_date: normalized.expiry_date,
            status: LegalDocStatus::Draft,
            file_path: normalized.file_path,
            notes: normalized.notes,
            created_by: created_by.to_string(),
            approved_by: String::new(),
            approved_at: String::new(),
            created_at: now_rfc3339(),
        };
        docs.insert(record.id, record.clone());
        Ok(record)
    }

    async fn approve_legal_document(&self, id: i64, approved_by: &str) -> Result<bool, StoreError> {
        let mut docs = self.legal_documents.write().await;
        let Some(doc) = docs.get_mut(&id) else {
            return Ok(false);
        };
        if doc.status != LegalDocStatus::Draft {
            return Ok(false);
        }
        doc.status = LegalDocStatus::Active;
        doc.approved_by = approved_by.to_string();
        doc.approved_at = now_rfc3339();
        Ok(true)
    }

    async fn set_legal_document_status(
        &self,
        id: i64,
        status: LegalDocStatus,
    ) -> Result<bool, StoreError> {
        let mut docs = self.legal_documents.write().await;
        let Some(doc) = docs.get_mut(&id) else {
            return Ok(false);
        };
        // Chỉ đánh dấu hết hạn/chấm dứt trên hồ sơ ĐANG hiệu lực — draft chưa
        // vào sổ (bỏ/sửa trực tiếp), expired/terminated là trạng thái kết.
        if doc.status != LegalDocStatus::Active {
            return Err(StoreError::Validation(format!(
                "hồ sơ #{} đang ở trạng thái `{}` — chỉ hồ sơ đang hiệu lực mới đánh dấu được hết hạn/chấm dứt",
                id,
                doc.status.as_str()
            )));
        }
        if !matches!(status, LegalDocStatus::Expired | LegalDocStatus::Terminated) {
            return Err(StoreError::Validation(
                "chỉ đánh dấu được `expired` hoặc `terminated` — không quay ngược vòng đời".into(),
            ));
        }
        doc.status = status;
        Ok(true)
    }
}
