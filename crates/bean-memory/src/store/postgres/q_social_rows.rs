//! Tầng đọc hàng cho nhóm social — bảng `social_accounts` và `social_posts`
//! (M37, domain marketing).
//!
//! sqlx 0.9 từ chối SQL động lúc compile (`SqlSafeStr`) nên danh sách cột SELECT
//! được định nghĩa sẵn bằng macro; hàm `*_from_row` map một `PgRow` sang kiểu
//! domain. `q_social.rs` (impl `SocialStore` duy nhất — Rust không cho tách impl
//! trait ra nhiều file, E0119) dùng chung cả hai.
//!
//! Token truy cập **không** nằm trong bảng: `credential_env` là tên biến trong
//! `secrets.env` (M29). Nhờ vậy mọi truy vấn đọc trả bản ghi an toàn để hiển
//! thị — tầng REST vẫn chịu trách nhiệm không trả giá trị token về client.

use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::store::{SocialAccount, SocialPost, SocialPostStatus};

/// sqlx 0.9 yêu cầu SQL là literal tĩnh (`SqlSafeStr`) — định nghĩa sẵn từng câu,
/// phần biến (now, id) đều qua bind.
macro_rules! social_select {
    ($suffix:expr) => {
        concat!(
            "SELECT id, platform, label, handle, credential_env, endpoint, notes, \
             enabled, created_at, updated_at FROM social_accounts ",
            $suffix
        )
    };
}

/// sqlx 0.9 yêu cầu SQL là literal tĩnh (`SqlSafeStr`) — định nghĩa sẵn từng câu
/// cho bảng `social_posts`.
macro_rules! social_post_select {
    ($suffix:expr) => {
        concat!(
            "SELECT id, account_id, text, title, status, scheduled_at, published_at, \
             platform_post_id, response_body, error, session_id, chat_id, \
             file_path, tiktok_options, created_at, updated_at FROM social_posts \
            ",
            $suffix
        )
    };
}

/// Map một hàng `social_posts` → [`SocialPost`] (infallible: mọi cột NOT NULL,
/// `status` qua `SocialPostStatus::from_str_raw`).
pub(super) fn post_from_row(row: &PgRow) -> SocialPost {
    SocialPost {
        id: row.get("id"),
        account_id: row.get("account_id"),
        text: row.get("text"),
        title: row.get("title"),
        status: SocialPostStatus::from_str_raw(row.get::<String, _>("status").as_str()),
        scheduled_at: row.get("scheduled_at"),
        published_at: row.get::<Option<String>, _>("published_at"),
        platform_post_id: row.get::<String, _>("platform_post_id"),
        response_body: row.get::<String, _>("response_body"),
        error: row.get::<String, _>("error"),
        session_id: row.get::<Option<i64>, _>("session_id"),
        chat_id: row.get::<Option<String>, _>("chat_id"),
        file_path: row.get::<String, _>("file_path"),
        tiktok_options: row.get::<serde_json::Value, _>("tiktok_options"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

/// Map một hàng `social_accounts` → [`SocialAccount`] (infallible: mọi cột đều
/// NOT NULL, `enabled` là INTEGER 0/1).
pub(super) fn account_from_row(row: &PgRow) -> SocialAccount {
    SocialAccount {
        id: row.get("id"),
        platform: row.get("platform"),
        label: row.get("label"),
        handle: row.get("handle"),
        credential_env: row.get("credential_env"),
        endpoint: row.get("endpoint"),
        notes: row.get("notes"),
        enabled: row.get::<i32, _>("enabled") != 0,
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}

pub(super) use social_post_select;
pub(super) use social_select;
