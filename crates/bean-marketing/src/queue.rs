//! Hàng đợi đăng bài mạng xã hội (M37 Phase 3).
//!
//! Worker chạy mỗi 30 giây, quét các bài `queued` đến hạn (`scheduled_at <= now`),
//! gọi `PublishClient::publish` rồi cập nhật trạng thái thành `published`/`failed`.
//! Không tự động retry (fail-closed theo D35.12).
//!
//! Khi đăng thành công/thất bại, gửi thông báo chủ động về đúng phiên sở hữu bài
//! qua `Router::notify` (kênh Telegram hoặc WebSocket `Notification` event).

use std::sync::Arc;

use bean_core::Router;
use bean_memory::StoreError;
use bean_types::{Outbound, OutboundKind, SessionId};
use chrono::Utc;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

use crate::{
    MAX_UPLOAD_BYTES, MarketingPublishParams, PublishAction, PublishClient, TiktokPostOptions,
};

/// Thời gian ticks của worker (giây) — cân bằng giữa độ trễ đăng và tải CPU.
const QUEUE_TICK_SECS: u64 = 30;

/// Gửi thông báo đăng bài thành công/thất bại về đúng kênh sở hữu bài.
///
/// Bỏ qua (không lỗi) khi bài không gắn phiên (`session_id`/`chat_id` trống) hoặc
/// không tra được thông tin phiên. Lỗi gửi chỉ được log, không làm fail bài —
/// trạng thái `published`/`failed` đã được ghi DB trước khi gọi đây.
async fn notify_post_result(
    store: &Arc<dyn bean_memory::Store>,
    router: &Arc<Router>,
    post: &bean_memory::SocialPost,
    ok: bool,
    detail: &str,
) {
    let Some(session_id) = post.session_id else {
        return;
    };
    let Some(chat_id) = post.chat_id.as_deref() else {
        return;
    };
    let Ok(Some(info)) = store.session_info(SessionId::new(session_id)).await else {
        return;
    };

    let text = if ok {
        format!("✅ Đã đăng bài [{}] thành công: {}", post.id, detail)
    } else {
        format!("❌ Đăng bài [{}] thất bại: {}", post.id, detail)
    };
    let out = Outbound {
        session_id: SessionId::new(session_id),
        message_id: post.id,
        text,
        kind: OutboundKind::Notification,
        action: None,
    };
    if let Err(e) = router.notify(&info.channel, chat_id, out).await {
        warn!(post_id = post.id, error = %e, "gửi thông báo đăng bài lỗi; lưu outbox");
    }
}

/// Chạy một lượt xuất hàng đợi: lấy các bài đến hạn, đăng từng bài, cập nhật trạng thái.
///
/// # Returns
/// Số bài đã được xử lý (đăng thành công hoặc thất bại).
pub async fn publish_due_once(
    store: Arc<dyn bean_memory::Store>,
    client: &PublishClient,
    router: Arc<Router>,
    now: &str,
) -> Result<usize, StoreError> {
    let due = store.due_social_posts(now).await?;
    if due.is_empty() {
        return Ok(0);
    }

    let mut processed = 0usize;
    for post in due {
        // Lấy tài khoản để biết platform/handle (publish_account tự kiểm tra enabled).
        // Dùng store trực tiếp vì PublishClient không expose list_accounts publicly.
        let accounts = store
            .list_social_accounts(true)
            .await
            .map_err(|e| StoreError::Internal(e.to_string()))?;
        let Some(account) = accounts.iter().find(|a| a.id == post.account_id) else {
            warn!(
                post_id = post.id,
                account_id = post.account_id,
                "tài khoản không tồn tại hoặc đã tắt — đánh failed"
            );
            store
                .mark_social_post_failed(
                    post.id,
                    "[account_not_found] tài khoản không tồn tại hoặc đã tắt",
                )
                .await?;
            notify_post_result(
                &store,
                &router,
                &post,
                false,
                "tài khoản không tồn tại hoặc đã tắt",
            )
            .await;
            processed += 1;
            continue;
        };

        // (D52.1) Options TikTok do admin chọn qua UI; JSON lỗi ⇒ đánh failed
        // với thông báo rõ thay vì đăng sai lựa chọn đã duyệt.
        let tiktok_options = if post.tiktok_options.is_null() {
            None
        } else {
            match TiktokPostOptions::from_json(&post.tiktok_options) {
                Ok(options) => options,
                Err(detail) => {
                    warn!(post_id = post.id, %detail, "tiktok_options không hợp lệ");
                    if let Err(e) = store
                        .mark_social_post_failed(
                            post.id,
                            &format!("[invalid_tiktok_options] {detail}"),
                        )
                        .await
                    {
                        error!(post_id = post.id, error = %e, "không cập nhật failed");
                    }
                    notify_post_result(&store, &router, &post, false, &detail).await;
                    processed += 1;
                    continue;
                }
            }
        };

        let params = MarketingPublishParams {
            text: post.text.clone(),
            title: Some(post.title.clone()),
            account_id: Some(post.account_id),
            file_path: (!post.file_path.is_empty()).then(|| post.file_path.clone()),
            tiktok_options,
            action: PublishAction::default(),
            post_id: None,
        };

        // (D52.1) Có file_path ⇒ đọc media qua workspace path-jail rồi đường
        // upload (TikTok/YouTube); text thuần giữ nguyên đường cũ. Trần đọc =
        // trần tổng: hàm upload từng nền tảng tự chặn trần riêng (TikTok 64MB,
        // YouTube 256MB) — không đọc hẹp hơn làm video hợp lệ bị từ chối.
        let media = match params.file_path.as_deref() {
            None => None,
            Some(path) => match client.read_workspace_media(path, MAX_UPLOAD_BYTES).await {
                Ok(media) => Some(media),
                Err(e) => {
                    warn!(post_id = post.id, error = %e, "đọc media thất bại");
                    if let Err(e) = store.mark_social_post_failed(post.id, &e.tagged()).await {
                        error!(post_id = post.id, error = %e, "không cập nhật failed");
                    }
                    notify_post_result(&store, &router, &post, false, &e.tagged()).await;
                    processed += 1;
                    continue;
                }
            },
        };

        match client.publish_with_media(&params, media).await {
            Ok(response_body) => {
                let platform_post_id = extract_platform_post_id(&response_body);
                let published_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                let ppid = platform_post_id.as_deref().unwrap_or("");
                if let Err(e) = store
                    .mark_social_post_published(post.id, ppid, &response_body, &published_at)
                    .await
                {
                    error!(post_id = post.id, error = %e, "không cập nhật published");
                } else {
                    info!(
                        post_id = post.id,
                        platform = %account.platform,
                        "đã đăng bài thành công"
                    );
                    notify_post_result(
                        &store,
                        &router,
                        &post,
                        true,
                        &platform_post_id.unwrap_or_else(|| response_body.clone()),
                    )
                    .await;
                }
            }
            Err(e) => {
                warn!(post_id = post.id, error = %e, "đăng bài thất bại");
                if let Err(e) = store.mark_social_post_failed(post.id, &e.tagged()).await {
                    error!(post_id = post.id, error = %e, "không cập nhật failed");
                }
                notify_post_result(&store, &router, &post, false, &e.tagged()).await;
            }
        }
        processed += 1;
    }
    Ok(processed)
}

/// Chạy worker hàng đợi liên tục cho đến khi `cancel` được kích hoạt.
///
/// Mỗi tick là `QUEUE_TICK_SECS` giây. Nếu tick bỏ lỡ (ví dụ hệ thống treo),
/// worker chạy ngay tiếp theo thay vì bỏ qua (`MissedTickBehavior::Delay`).
pub async fn run_post_queue_worker(
    store: Arc<dyn bean_memory::Store>,
    client: Arc<PublishClient>,
    router: Arc<Router>,
    cancel: CancellationToken,
) {
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(QUEUE_TICK_SECS));
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);

    info!(
        tick_secs = QUEUE_TICK_SECS,
        "worker hàng đợi đăng bài đã khởi động"
    );
    loop {
        tokio::select! {
            _ = interval.tick() => {
                let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                if let Err(e) = publish_due_once(Arc::clone(&store), &client, Arc::clone(&router), &now).await {
                    error!(error = %e, "lỗi khi xử lý hàng đợi đăng bài");
                }
            }
            _ = cancel.cancelled() => {
                info!("worker hàng đợi đăng bài đang dừng theo yêu cầu");
                return;
            }
        }
    }
}

/// Trích xuất `platform_post_id` từ phản hồi nền tảng (JSON có thể là `"id": "123"`
/// hoặc chuỗi thô). Trả `None` nếu không nhận dạng được — bản ghi vẫn đánh `published`
/// nhưng không ghi ID nền tảng.
pub(crate) fn extract_platform_post_id(body: &str) -> Option<String> {
    // Thử parse JSON đầu tiên.
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(id) = value.get("id").and_then(|v| v.as_str()) {
            return Some(id.to_string());
        }
        // Một số nền tảng trả {"data": {"id": "..."}}.
        if let Some(data) = value.get("data").and_then(|v| v.as_object())
            && let Some(id) = data.get("id").and_then(|v| v.as_str())
        {
            return Some(id.to_string());
        }
    }
    // Fallback: nếu phản hồi trông như ID thuần (không khoảng trắng, dài < 128).
    let trimmed = body.trim();
    if !trimmed.is_empty()
        && trimmed.len() < 128
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    {
        return Some(trimmed.to_string());
    }
    None
}
