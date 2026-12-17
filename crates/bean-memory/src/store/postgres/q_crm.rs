//! Sổ CRM (M43) — `impl CrmStore for PostgresStore`, bảng `crm_contacts` +
//! `crm_touches` (migration `20261217000003_crm.sql`).
//!
//! Ngữ nghĩa phải **khớp bản in-memory** (`memory_crm.rs`): mọi validate đi
//! qua [`crate::store::crm_rules`] — một nguồn chân lý cho cả hai bản; hợp
//! đồng này được test contract trong `tests/crm.rs` canh. Hai bảng, 7 hàm
//! đọc/ghi thuần nên gom một file — vẫn dưới trần 300 dòng của test kiến trúc.

use bean_db::DbPool;
use sqlx::Row;

use super::PostgresStore;

use crate::store::crm_rules::{
    COMPANY_MAX, NAME_MAX, NEXT_ACTION_MAX, NOTES_MAX, PHONE_MAX, SUMMARY_MAX, validate_email,
    validate_optional_date, validate_text,
};
use crate::store::shared::now_rfc3339;
use crate::store::types::{
    CrmContact, CrmStatus, CrmTouch, NewCrmContact, NewCrmTouch, StoreError,
};
use crate::traits::traits::CrmStore;

// sqlx 0.9 yêu cầu SQL literal (`&'static str`) nên danh sách cột viết nguyên
// trong từng truy vấn — không format! động.

#[async_trait::async_trait]
impl CrmStore for PostgresStore {
    async fn list_crm_contacts(
        &self,
        query: Option<&str>,
        include_archived: bool,
        limit: u32,
    ) -> Result<Vec<CrmContact>, StoreError> {
        list_crm_contacts(&self.pool, query, include_archived, limit).await
    }

    async fn get_crm_contact(&self, id: i64) -> Result<Option<CrmContact>, StoreError> {
        let row = sqlx::query(
            "SELECT id, name, company, email, phone, status, notes, created_by, created_at \
             FROM crm_contacts WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|row| contact_from_row(&row)).transpose()
    }

    async fn create_crm_contact(
        &self,
        contact: &NewCrmContact,
        created_by: &str,
    ) -> Result<CrmContact, StoreError> {
        create_crm_contact(&self.pool, contact, created_by).await
    }

    async fn archive_crm_contact(&self, id: i64) -> Result<bool, StoreError> {
        let result = sqlx::query(
            "UPDATE crm_contacts SET status = 'archived' WHERE id = $1 AND status = 'active'",
        )
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    async fn list_crm_touches(
        &self,
        contact_id: i64,
        limit: u32,
    ) -> Result<Vec<CrmTouch>, StoreError> {
        let rows = sqlx::query(
            "SELECT id, contact_id, summary, next_action, next_action_date, created_by, created_at \
             FROM crm_touches WHERE contact_id = $1 ORDER BY id DESC LIMIT $2",
        )
        .bind(contact_id)
        .bind(i32::try_from(limit).unwrap_or(i32::MAX))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(touch_from_row).collect()
    }

    async fn create_crm_touch(
        &self,
        touch: &NewCrmTouch,
        created_by: &str,
    ) -> Result<CrmTouch, StoreError> {
        create_crm_touch(&self.pool, touch, created_by).await
    }

    async fn crm_followups_due(
        &self,
        as_of: &str,
        days_ahead: u32,
        limit: u32,
    ) -> Result<Vec<(CrmContact, CrmTouch)>, StoreError> {
        crm_followups_due(&self.pool, as_of, days_ahead, limit).await
    }
}

/// Map một hàng `crm_contacts` sang kiểu domain; giá trị trạng thái lạ là
/// lỗi — dữ liệu lạ phải lộ ra thay vì bị im lặng quy về `active`.
fn contact_from_row(row: &sqlx::postgres::PgRow) -> Result<CrmContact, StoreError> {
    Ok(CrmContact {
        id: row.try_get::<i64, _>("id")?,
        name: row.try_get("name")?,
        company: row.try_get("company")?,
        email: row.try_get("email")?,
        phone: row.try_get("phone")?,
        status: CrmStatus::parse(&row.try_get::<String, _>("status")?)?,
        notes: row.try_get("notes")?,
        created_by: row.try_get("created_by")?,
        created_at: row.try_get("created_at")?,
    })
}

/// Map một hàng `crm_touches` sang kiểu domain.
fn touch_from_row(row: &sqlx::postgres::PgRow) -> Result<CrmTouch, StoreError> {
    Ok(CrmTouch {
        id: row.try_get::<i64, _>("id")?,
        contact_id: row.try_get("contact_id")?,
        summary: row.try_get("summary")?,
        next_action: row.try_get("next_action")?,
        next_action_date: row.try_get("next_action_date")?,
        created_by: row.try_get("created_by")?,
        created_at: row.try_get("created_at")?,
    })
}

async fn list_crm_contacts(
    pool: &DbPool,
    query: Option<&str>,
    include_archived: bool,
    limit: u32,
) -> Result<Vec<CrmContact>, StoreError> {
    let needle = query.map(str::trim).filter(|q| !q.is_empty());
    let rows = sqlx::query(
        "SELECT id, name, company, email, phone, status, notes, created_by, created_at \
         FROM crm_contacts \
         WHERE ($1::bool OR status = 'active') \
           AND ($2::text IS NULL OR name LIKE '%' || $2 || '%' \
             OR company LIKE '%' || $2 || '%' OR email LIKE '%' || $2 || '%') \
         ORDER BY id LIMIT $3",
    )
    .bind(include_archived)
    .bind(needle)
    .bind(i32::try_from(limit).unwrap_or(i32::MAX))
    .fetch_all(pool)
    .await?;
    rows.iter().map(contact_from_row).collect()
}

async fn create_crm_contact(
    pool: &DbPool,
    contact: &NewCrmContact,
    created_by: &str,
) -> Result<CrmContact, StoreError> {
    // Validate giống bản memory — cùng luật, cùng thông điệp (crm_rules là
    // `pub(super)` nên postgres/ dùng trực tiếp: một nguồn chân lý).
    let name = validate_text(&contact.name, "tên liên hệ", NAME_MAX, true)?;
    let company = validate_text(&contact.company, "công ty", COMPANY_MAX, false)?;
    let email = validate_email(&contact.email)?;
    let phone = validate_text(&contact.phone, "số điện thoại", PHONE_MAX, false)?;
    let notes = validate_text(&contact.notes, "ghi chú", NOTES_MAX, false)?;
    let row = sqlx::query(
        "INSERT INTO crm_contacts (name, company, email, phone, status, notes, created_by, created_at) \
         VALUES ($1, $2, $3, $4, 'active', $5, $6, $7) \
         RETURNING id, name, company, email, phone, status, notes, created_by, created_at",
    )
    .bind(&name)
    .bind(&company)
    .bind(&email)
    .bind(&phone)
    .bind(&notes)
    .bind(created_by)
    .bind(now_rfc3339())
    .fetch_one(pool)
    .await?;
    contact_from_row(&row)
}

async fn create_crm_touch(
    pool: &DbPool,
    touch: &NewCrmTouch,
    created_by: &str,
) -> Result<CrmTouch, StoreError> {
    // Validate giống bản memory — cùng luật, cùng thông điệp.
    let summary = validate_text(&touch.summary, "tóm tắt", SUMMARY_MAX, true)?;
    let next_action = validate_text(&touch.next_action, "việc tiếp theo", NEXT_ACTION_MAX, false)?;
    let next_action_date = validate_optional_date(&touch.next_action_date, "ngày việc tiếp theo")?;
    // Liên hệ phải tồn tại — kiểm tường minh trước khi INSERT để thông điệp
    // khớp bản memory thay vì để lỗi FK lộ thô.
    let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM crm_contacts WHERE id = $1")
        .bind(touch.contact_id)
        .fetch_optional(pool)
        .await?;
    if exists.is_none() {
        return Err(StoreError::Validation(format!(
            "liên hệ CRM không tồn tại: #{}",
            touch.contact_id
        )));
    }
    let row = sqlx::query(
        "INSERT INTO crm_touches (contact_id, summary, next_action, next_action_date, created_by, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6) \
         RETURNING id, contact_id, summary, next_action, next_action_date, created_by, created_at",
    )
    .bind(touch.contact_id)
    .bind(&summary)
    .bind(&next_action)
    .bind(&next_action_date)
    .bind(created_by)
    .bind(now_rfc3339())
    .fetch_one(pool)
    .await?;
    touch_from_row(&row)
}

async fn crm_followups_due(
    pool: &DbPool,
    as_of: &str,
    days_ahead: u32,
    limit: u32,
) -> Result<Vec<(CrmContact, CrmTouch)>, StoreError> {
    // Cửa sổ tính ở Rust (khớp bản memory): deadline = as_of + days_ahead.
    // Ngày lưu dạng YYYY-MM-DD chuẩn hoá nên so sánh chuỗi là đúng thứ tự.
    let trimmed = as_of.trim();
    let as_of_date = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").map_err(|_| {
        StoreError::Validation(format!(
            "ngày mốc không hợp lệ: `{as_of}` (cần định dạng YYYY-MM-DD)"
        ))
    })?;
    let deadline = as_of_date
        .checked_add_days(chrono::Days::new(u64::from(days_ahead)))
        .ok_or_else(|| {
            StoreError::Validation(format!("khoảng nhìn `days_ahead` quá lớn: {days_ahead}"))
        })?
        .format("%Y-%m-%d")
        .to_string();
    let rows = sqlx::query(
        "SELECT c.id AS c_id, c.name AS c_name, c.company AS c_company, c.email AS c_email, \
                c.phone AS c_phone, c.status AS c_status, c.notes AS c_notes, \
                c.created_by AS c_created_by, c.created_at AS c_created_at, \
                t.id AS t_id, t.contact_id AS t_contact_id, t.summary AS t_summary, \
                t.next_action AS t_next_action, t.next_action_date AS t_next_action_date, \
                t.created_by AS t_created_by, t.created_at AS t_created_at \
         FROM (SELECT DISTINCT ON (contact_id) * FROM crm_touches \
               WHERE next_action_date <> '' AND next_action_date <= $1 \
               ORDER BY contact_id, id DESC) t \
         JOIN crm_contacts c ON c.id = t.contact_id AND c.status = 'active' \
         ORDER BY c.id LIMIT $2",
    )
    .bind(&deadline)
    .bind(i32::try_from(limit).unwrap_or(i32::MAX))
    .fetch_all(pool)
    .await?;
    let mut due = Vec::with_capacity(rows.len());
    for row in &rows {
        // Format string Rust không hỗ trợ `{row.field}` — bind biến local trước.
        let contact = CrmContact {
            id: row.try_get("c_id")?,
            name: row.try_get("c_name")?,
            company: row.try_get("c_company")?,
            email: row.try_get("c_email")?,
            phone: row.try_get("c_phone")?,
            status: CrmStatus::parse(&row.try_get::<String, _>("c_status")?)?,
            notes: row.try_get("c_notes")?,
            created_by: row.try_get("c_created_by")?,
            created_at: row.try_get("c_created_at")?,
        };
        let touch = CrmTouch {
            id: row.try_get("t_id")?,
            contact_id: row.try_get("t_contact_id")?,
            summary: row.try_get("t_summary")?,
            next_action: row.try_get("t_next_action")?,
            next_action_date: row.try_get("t_next_action_date")?,
            created_by: row.try_get("t_created_by")?,
            created_at: row.try_get("t_created_at")?,
        };
        due.push((contact, touch));
    }
    Ok(due)
}
