//! (M24/M37/M46) Đăng ký domain marketing — publish, sổ tài khoản mạng xã hội,
//! hàng đợi bài đăng và live chat YouTube. Tách khỏi `registry.rs` để composition
//! root giữ dưới trần kiến trúc (tests/architecture.rs).

use std::sync::Arc;

use anyhow::{Context, Result};
use bean_marketing::{
    LiveChatClient, PublishClient, live_chat_read, live_chat_reply, marketing_draft,
    marketing_publish, social_accounts_list, social_post_schedule, social_posts_list,
};
use bean_tools::ToolRegistry;
use bean_types::Config;
use secrecy::SecretString;

use crate::runtime::{secret_snapshot, secret_store};

/// Đăng ký mọi tool marketing và trả về `Some(client)` dùng chung — `serve.rs`
/// cầm bản sao để spawn worker hàng đợi đăng bài (M37 Phase 3). Trả `None` khi
/// `[marketing].enabled = false`.
pub(super) fn register(
    config: &Config,
    registry: &mut ToolRegistry,
    store: Arc<dyn bean_core::Store>,
    workspace: Arc<dyn bean_tools::WorkspaceFs>,
) -> Result<Option<Arc<PublishClient>>> {
    if !config.marketing.enabled {
        return Ok(None);
    }
    // Tên riêng để không che `store: Arc<dyn Store>` của tham số hàm —
    // `social_accounts_list` cần store dữ liệu, không phải kho secret.
    let marketing_secrets = secret_store(config);
    let snapshot = secret_snapshot(&marketing_secrets);
    let get_secret = bean_settings::env_first_lookup(snapshot.as_ref());
    let key = config
        .resolve_marketing_key_with(&get_secret)
        .context("đọc credential marketing thất bại")?;
    let secrets_path = marketing_secrets.path().to_path_buf();
    // Resolver dùng chung cho publish và live chat (token resolve từng lần
    // gọi theo thứ tự env > secrets.env — D19.3).
    let resolve_token: bean_marketing::TokenResolver = Arc::new(move |name: &str| {
        if let Ok(value) = std::env::var(name)
            && !value.trim().is_empty()
        {
            return Some(SecretString::from(value));
        }
        bean_settings::SecretStore::new(secrets_path.clone())
            .snapshot()
            .ok()
            .and_then(|snapshot| snapshot.get(name))
    });
    let client = PublishClient::new(&config.marketing, key)
        // (M37) Sổ tài khoản: token resolve từng lần gọi theo thứ tự
        // env > secrets.env (D19.3) — token thêm qua UI sau khi bean start
        // vẫn được dùng ngay, không cache trong client.
        .with_accounts(store.clone(), Arc::clone(&resolve_token))
        // (D52.1) Worker hàng đợi đọc file media của bài qua cùng path jail
        // với tool (`ToolCtx.workspace`) — bài TikTok/YouTube có file đăng được.
        .with_workspace(workspace);
    if !client.is_configured() {
        tracing::warn!(
            "marketing đang bật nhưng chưa có cấu hình [marketing] và sổ tài khoản đang trống — \
             marketing_publish sẽ ở CHẾ ĐỘ STUB, KHÔNG đăng được gì"
        );
    }
    // Chia sẻ cùng một PublishClient giữa tool `marketing_publish` và worker hàng đợi
    // (M37 Phase 3). `PublishClient: Clone` — các bên giữ bản sao độc lập nhưng chung
    // cùng `Arc<dyn BearerPoster>` bên trong qua trường `http`.
    let shared = Arc::new(client.clone());
    registry
        .register(marketing_publish(client))
        .context("đăng ký tool marketing_publish thất bại")?;
    registry
        .register(marketing_draft())
        .context("đăng ký tool marketing_draft thất bại")?;
    // (M37) Sổ tài khoản mạng xã hội — chỉ đọc; `account_id` trong output
    // là khoá publish theo tài khoản ở Phase 2.
    registry
        .register(social_accounts_list(store.clone()))
        .context("đăng ký tool social_accounts_list thất bại")?;
    // (M37 Phase 3) Hàng đợi bài đăng: tạo bài (draft) và liệt kê hàng đợi.
    registry
        .register(social_post_schedule(store.clone()))
        .context("đăng ký tool social_post_schedule thất bại")?;
    registry
        .register(social_posts_list(store.clone()))
        .context("đăng ký tool social_posts_list thất bại")?;
    // Live chat YouTube (M46): đọc bình luận (Safe) + trả lời có duyệt
    // (Dangerous) — tái dùng cùng client HTTP an toàn và resolver token
    // của publish. Thiếu HTTP client lúc khởi động ⇒ bỏ qua, không chặn.
    if let Some(http) = shared.http() {
        let live_chat_client = LiveChatClient::new(http).with_accounts(store, resolve_token);
        registry
            .register(live_chat_read(live_chat_client.clone()))
            .context("đăng ký tool live_chat_read thất bại")?;
        registry
            .register(live_chat_reply(live_chat_client))
            .context("đăng ký tool live_chat_reply thất bại")?;
    } else {
        tracing::warn!(
            "không dựng được HTTP client cho marketing — bỏ qua tool live_chat_read/live_chat_reply"
        );
    }
    Ok(Some(shared))
}
