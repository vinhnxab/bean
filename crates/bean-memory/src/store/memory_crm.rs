//! `CrmStore` của [`MemoryStore`] — sổ liên hệ + lượt tiếp xúc M43, tách khỏi
//! `memory.rs` cùng mẫu với `memory_legal.rs`.
//!
//! Ngữ nghĩa phải **khớp bản PostgreSQL** (`postgres/q_crm.rs`): mọi validate
//! đi qua [`super::crm_rules`] (một nguồn chân lý cho cả hai bản); test
//! contract trong `tests/crm.rs` canh cả hai bản.

use super::crm_rules::{
    COMPANY_MAX, NAME_MAX, NEXT_ACTION_MAX, NOTES_MAX, PHONE_MAX, SUMMARY_MAX, validate_email,
    validate_optional_date, validate_text,
};
use super::memory::MemoryStore;
use super::shared::now_rfc3339;
use super::types::{CrmContact, CrmStatus, CrmTouch, NewCrmContact, NewCrmTouch, StoreError};
use crate::traits::traits::CrmStore;

impl MemoryStore {
    /// Validate một liên hệ mới rồi trả dữ liệu đã chuẩn hoá (trim) — dùng
    /// chung bởi `create_crm_contact`.
    fn validate_new_crm_contact(contact: &NewCrmContact) -> Result<NormalizedContact, StoreError> {
        let name = validate_text(&contact.name, "tên liên hệ", NAME_MAX, true)?;
        let company = validate_text(&contact.company, "công ty", COMPANY_MAX, false)?;
        let email = validate_email(&contact.email)?;
        let phone = validate_text(&contact.phone, "số điện thoại", PHONE_MAX, false)?;
        let notes = validate_text(&contact.notes, "ghi chú", NOTES_MAX, false)?;
        Ok(NormalizedContact {
            name,
            company,
            email,
            phone,
            notes,
        })
    }

    /// Validate một lượt tiếp xúc mới — dùng chung bởi `create_crm_touch`.
    fn validate_new_crm_touch(touch: &NewCrmTouch) -> Result<NormalizedTouch, StoreError> {
        let summary = validate_text(&touch.summary, "tóm tắt", SUMMARY_MAX, true)?;
        let next_action =
            validate_text(&touch.next_action, "việc tiếp theo", NEXT_ACTION_MAX, false)?;
        let next_action_date =
            validate_optional_date(&touch.next_action_date, "ngày việc tiếp theo")?;
        Ok(NormalizedTouch {
            summary,
            next_action,
            next_action_date,
        })
    }
}

/// Liên hệ đã qua validate, sẵn sàng ghi vào sổ.
struct NormalizedContact {
    name: String,
    company: String,
    email: String,
    phone: String,
    notes: String,
}

/// Lượt tiếp xúc đã qua validate, sẵn sàng ghi vào sổ.
struct NormalizedTouch {
    summary: String,
    next_action: String,
    next_action_date: String,
}

#[async_trait::async_trait]
impl CrmStore for MemoryStore {
    async fn list_crm_contacts(
        &self,
        query: Option<&str>,
        include_archived: bool,
        limit: u32,
    ) -> Result<Vec<CrmContact>, StoreError> {
        let contacts = self.crm_contacts.read().await;
        let take = usize::try_from(limit).unwrap_or(usize::MAX);
        // Câu truy vấn rỗng coi như không lọc — khớp điều kiện SQL bản PG.
        let needle = query.map(str::trim).filter(|q| !q.is_empty());
        Ok(contacts
            .values()
            .filter(|contact| include_archived || contact.status == CrmStatus::Active)
            .filter(|contact| {
                needle.is_none_or(|q| {
                    contact.name.contains(q)
                        || contact.company.contains(q)
                        || contact.email.contains(q)
                })
            })
            .take(take)
            .cloned()
            .collect())
    }

    async fn get_crm_contact(&self, id: i64) -> Result<Option<CrmContact>, StoreError> {
        Ok(self.crm_contacts.read().await.get(&id).cloned())
    }

    async fn create_crm_contact(
        &self,
        contact: &NewCrmContact,
        created_by: &str,
    ) -> Result<CrmContact, StoreError> {
        let normalized = Self::validate_new_crm_contact(contact)?;
        let mut contacts = self.crm_contacts.write().await;
        let mut next = self.next_crm_contact_id.write().await;
        let id = i64::try_from(*next).unwrap_or(i64::MAX);
        *next = next.saturating_add(1);
        drop(next);
        let record = CrmContact {
            id,
            name: normalized.name,
            company: normalized.company,
            email: normalized.email,
            phone: normalized.phone,
            status: CrmStatus::Active,
            notes: normalized.notes,
            created_by: created_by.to_string(),
            created_at: now_rfc3339(),
        };
        contacts.insert(record.id, record.clone());
        Ok(record)
    }

    async fn archive_crm_contact(&self, id: i64) -> Result<bool, StoreError> {
        let mut contacts = self.crm_contacts.write().await;
        let Some(contact) = contacts.get_mut(&id) else {
            return Ok(false);
        };
        if contact.status != CrmStatus::Active {
            return Ok(false);
        }
        contact.status = CrmStatus::Archived;
        Ok(true)
    }

    async fn list_crm_touches(
        &self,
        contact_id: i64,
        limit: u32,
    ) -> Result<Vec<CrmTouch>, StoreError> {
        let touches = self.crm_touches.read().await;
        let take = usize::try_from(limit).unwrap_or(usize::MAX);
        // Vec push theo id tăng dần — duyệt ngược là mới nhất trước.
        Ok(touches
            .iter()
            .rev()
            .filter(|touch| touch.contact_id == contact_id)
            .take(take)
            .cloned()
            .collect())
    }

    async fn create_crm_touch(
        &self,
        touch: &NewCrmTouch,
        created_by: &str,
    ) -> Result<CrmTouch, StoreError> {
        let normalized = Self::validate_new_crm_touch(touch)?;
        // Liên hệ phải tồn tại — kiểm tường minh để thông điệp khớp bản PG
        // (bản PG cũng kiểm trước khi INSERT, thay vì để lỗi FK lộ thô).
        if !self
            .crm_contacts
            .read()
            .await
            .contains_key(&touch.contact_id)
        {
            return Err(StoreError::Validation(format!(
                "liên hệ CRM không tồn tại: #{}",
                touch.contact_id
            )));
        }
        let mut touches = self.crm_touches.write().await;
        let mut next = self.next_crm_touch_id.write().await;
        let id = i64::try_from(*next).unwrap_or(i64::MAX);
        *next = next.saturating_add(1);
        drop(next);
        let record = CrmTouch {
            id,
            contact_id: touch.contact_id,
            summary: normalized.summary,
            next_action: normalized.next_action,
            next_action_date: normalized.next_action_date,
            created_by: created_by.to_string(),
            created_at: now_rfc3339(),
        };
        touches.push(record.clone());
        Ok(record)
    }

    async fn crm_followups_due(
        &self,
        as_of: &str,
        days_ahead: u32,
        limit: u32,
    ) -> Result<Vec<(CrmContact, CrmTouch)>, StoreError> {
        let trimmed = as_of.trim();
        let as_of_date = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").map_err(|_| {
            StoreError::Validation(format!(
                "ngày mốc không hợp lệ: `{as_of}` (cần định dạng YYYY-MM-DD)"
            ))
        })?;
        // checked để không panic khi days_ahead quá lớn — lỗi nghiệp vụ, không crash.
        let deadline = as_of_date
            .checked_add_days(chrono::Days::new(u64::from(days_ahead)))
            .ok_or_else(|| {
                StoreError::Validation(format!("khoảng nhìn `days_ahead` quá lớn: {days_ahead}"))
            })?
            .format("%Y-%m-%d")
            .to_string();
        let contacts = self.crm_contacts.read().await;
        let touches = self.crm_touches.read().await;
        let take = usize::try_from(limit).unwrap_or(usize::MAX);
        let mut due = Vec::new();
        for contact in contacts.values() {
            if contact.status != CrmStatus::Active {
                continue;
            }
            // Lượt tiếp xúc MỚI NHẤT của liên hệ có mốc trong cửa sổ — duyệt
            // ngược (id giảm dần) tìm được ngay bản ghi mới nhất.
            let Some(latest) = touches
                .iter()
                .rev()
                .filter(|touch| touch.contact_id == contact.id)
                .filter(|touch| {
                    !touch.next_action_date.is_empty()
                        && touch.next_action_date.as_str() <= deadline.as_str()
                })
                .max_by_key(|touch| touch.id)
            else {
                continue;
            };
            due.push((contact.clone(), latest.clone()));
            if due.len() >= take {
                break;
            }
        }
        Ok(due)
    }
}
