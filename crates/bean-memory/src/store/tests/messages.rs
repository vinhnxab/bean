//! Lịch sử tin nhắn: phân trang `limit`/`before_seq` và compaction (mục 8.3)
//! với `FakeProvider` — tóm tắt phần cũ, giữ cặp tool_use/tool_result nguyên.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Mutex;

use bean_llm::{ChatRequest, FakeProvider, LlmError, LlmProvider};
use bean_types::{Config, LlmResponse, Message, Role};

use super::tool_round;
use crate::safe_cut::check_no_orphan_result;
use crate::store::{MemoryStore, Store};

/// Chết 404 cho model được chỉ định, ghi lại đường gọi các model.
#[derive(Debug)]
struct DeadSmallModel {
    fail_model: String,
    path: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl LlmProvider for DeadSmallModel {
    async fn chat(&self, _req: ChatRequest<'_>) -> Result<LlmResponse, LlmError> {
        self.path.lock().unwrap().push("chat".into());
        Ok(LlmResponse::text_only("TÓM TẮT qua chat"))
    }
    async fn chat_with_model(
        &self,
        _req: ChatRequest<'_>,
        model: &str,
    ) -> Result<LlmResponse, LlmError> {
        self.path
            .lock()
            .unwrap()
            .push(format!("with_model:{model}"));
        if model == self.fail_model {
            return Err(LlmError::HttpStatus {
                status: 404,
                body: "model không tồn tại".into(),
            });
        }
        Ok(LlmResponse::text_only("TÓM TẮT: đang làm việc X"))
    }
    fn name(&self) -> &'static str {
        "dead-small"
    }
}

/// `limit` giữ **message cuối**, `before_seq` phân trang ngược, `seq` bắt đầu từ 1.
/// `limit = 0` nghĩa là **không giới hạn** (hợp đồng `sql_limit`/`pg_limit`) — đây
/// chính là chỗ bắt lỗi PG bind thẳng `LIMIT 0` (trả rỗng).
#[tokio::test]
async fn history_honours_limit_and_paging() {
    async fn flow(store: &impl Store) {
        let session = store.ensure_session("cli", "local", "").await.unwrap();
        for index in 0..5 {
            store
                .append(session, Message::user(format!("tin {index}")))
                .await
                .unwrap();
        }
        assert_eq!(store.history(session, None, 0).await.unwrap().len(), 5);
        let last_two = store.history(session, None, 2).await.unwrap();
        assert_eq!(last_two.len(), 2);
        assert_eq!(last_two[0].text.as_deref(), Some("tin 3"));
        assert_eq!(last_two[1].text.as_deref(), Some("tin 4"));
        let page = store.history(session, Some(3), 2).await.unwrap();
        assert_eq!(page.len(), 2);
        assert_eq!(page[0].text.as_deref(), Some("tin 0"));
        assert_eq!(page[1].text.as_deref(), Some("tin 1"));
        let stored = store.list_messages(session, None, 0).await.unwrap();
        assert_eq!(stored[0].seq, 1);
        assert_eq!(stored[4].seq, 5);
    }
    flow(&MemoryStore::new()).await;
    // M32: leg PostgreSQL — q_message.rs (append FOR UPDATE cấp seq trong tx,
    // history/list_messages phân trang, `pg_limit(0)` = không giới hạn).
    if let Some(pg) = super::pg::open().await {
        flow(&*pg).await;
    }
}

/// Compaction (mục 8.3): tóm tắt phần cũ, giữ phần gần đây, **không** tách cặp tool.
#[tokio::test]
async fn compaction_keeps_tool_pairs_and_saves_summary() {
    async fn flow(store: &impl Store) {
        let session = store.ensure_session("cli", "local", "").await.unwrap();
        let filler = "dữ liệu khá dài để đo ngân sách token ".repeat(5);
        let filler = filler.as_str();
        for index in 0..12 {
            for message in tool_round(index, filler) {
                store.append(session, message).await.unwrap();
            }
        }
        assert_eq!(store.count(session).await.unwrap(), 36);

        let mut config = Config::default();
        config.agent.context_budget_tokens = 1_000;
        let provider = FakeProvider::new(vec![LlmResponse::text_only("TÓM TẮT: đang làm việc X")]);
        let llm: &dyn LlmProvider = &provider;
        store.compact(session, llm, &config).await.unwrap();

        assert_eq!(
            store.summary(session).await.unwrap().as_deref(),
            Some("TÓM TẮT: đang làm việc X")
        );
        // Giữ 20 message cuối ⇒ bắt đầu ở `user` của lượt thứ 7 (index 18).
        assert_eq!(store.count(session).await.unwrap(), 18);
        let history = store.history(session, None, 0).await.unwrap();
        assert_eq!(history.first().map(|m| m.role), Some(Role::User));
        assert!(
            check_no_orphan_result(&history, 0),
            "compaction đã tách cặp assistant/tool"
        );
        assert_eq!(
            history.last().unwrap().tool_call_id.as_deref(),
            Some("c11"),
            "phải giữ nguyên lượt gần nhất"
        );
        // Nội dung đã bị xoá không còn trong FTS.
        assert!(
            store
                .memory_search("kết quả 0", None)
                .await
                .unwrap()
                .is_empty()
        );
    }
    flow(&MemoryStore::new()).await;
    // M32: leg PostgreSQL — compaction đi qua list_messages(limit=0)/summary/
    // save_summary/delete_before; nếu PG hiểu 0 là LIMIT 0 thì flow này chết ngay
    // (compaction thấy lịch sử rỗng, count vẫn 36).
    if let Some(pg) = super::pg::open().await {
        flow(&*pg).await;
    }
}

/// `small_model` chết (404 — vd model ID cũ sau khi đổi provider) thì compaction vẫn
/// phải chạy trên model chính: best-effort không được biến thành mất-vĩnh-viễn.
#[tokio::test]
async fn compaction_survives_dead_small_model_via_main_fallback() {
    flow_dead_small_model(&MemoryStore::new()).await;
    // M32: leg PostgreSQL — cùng ngữ nghĩa fallback model chính khi small chết.
    if let Some(pg) = super::pg::open().await {
        flow_dead_small_model(&*pg).await;
    }
}

async fn flow_dead_small_model(store: &impl Store) {
    let session = store.ensure_session("cli", "local", "").await.unwrap();
    let filler = "dữ liệu khá dài để đo ngân sách token ".repeat(5);
    let filler = filler.as_str();
    for index in 0..12 {
        for message in tool_round(index, filler) {
            store.append(session, message).await.unwrap();
        }
    }

    let mut config = Config::default();
    config.agent.context_budget_tokens = 1_000;
    config.llm.model = "re-chinh".into();
    config.llm.small_model = Some("re-che-chet".into());
    let provider = DeadSmallModel {
        fail_model: "re-che-chet".into(),
        path: Mutex::new(Vec::new()),
    };
    let llm: &dyn LlmProvider = &provider;
    store.compact(session, llm, &config).await.unwrap();

    // Compaction vẫn hoàn tất trên model chính.
    assert_eq!(
        store.summary(session).await.unwrap().as_deref(),
        Some("TÓM TẮT: đang làm việc X")
    );
    assert_eq!(store.count(session).await.unwrap(), 18);
    // Đường gọi: small trước (404) rồi model chính — không thử model chết lần hai.
    assert_eq!(
        *provider.path.lock().unwrap(),
        ["with_model:re-che-chet", "with_model:re-chinh"]
    );
}

/// Dưới ngưỡng 70% thì **không** gọi LLM và không đụng vào lịch sử.
#[tokio::test]
async fn compaction_skipped_when_under_budget() {
    async fn flow(store: &impl Store) {
        let session = store.ensure_session("cli", "local", "").await.unwrap();
        store
            .append(session, Message::user("một câu ngắn"))
            .await
            .unwrap();
        let config = Config::default();
        // Có sẵn câu trả lời ⇒ nếu bị gọi thì `summary` sẽ khác `None`.
        let provider = FakeProvider::new(vec![LlmResponse::text_only("không được gọi")]);
        let llm: &dyn LlmProvider = &provider;
        store.compact(session, llm, &config).await.unwrap();
        assert!(store.summary(session).await.unwrap().is_none());
        assert_eq!(store.count(session).await.unwrap(), 1);
    }
    flow(&MemoryStore::new()).await;
    if let Some(pg) = super::pg::open().await {
        flow(&*pg).await;
    }
}

/// OOM 2026-12-27: `list_messages` chỉ giữ payload base64 cho
/// `KEEP_IMAGE_MESSAGES` ảnh **mới nhất** của phiên; ảnh cũ bị thay bằng ghi chú
/// văn bản (RAM mỗi lần dựng context không tỉ lệ với tổng số ảnh). REST đọc
/// nguyên vẹn qua `list_message_records`.
#[tokio::test]
async fn list_messages_strips_stale_image_payloads() {
    use bean_types::ImageBlock;

    async fn flow(store: &impl Store) {
        let session = store.ensure_session("cli", "local", "").await.unwrap();
        for index in 0..4 {
            let image = ImageBlock::new(
                "image/png",
                format!("payload-{index}"),
                format!("{index:064x}"),
            )
            .unwrap();
            store
                .append(
                    session,
                    Message::tool_with_image(
                        format!("call-{index}"),
                        format!("ảnh {index}"),
                        image,
                    ),
                )
                .await
                .unwrap();
        }

        let listed = store.list_messages(session, None, 0).await.unwrap();
        assert_eq!(listed.len(), 4);
        for (index, stored) in listed.iter().enumerate() {
            let message = &stored.message;
            if index < 2 {
                // Hai ảnh cũ: đã strip payload, thay bằng ghi chú.
                assert!(
                    message.image.is_none(),
                    "ảnh seq {} phải bị strip",
                    index + 1
                );
                let text = message.text.as_deref().unwrap_or_default();
                assert!(
                    text.contains(crate::store::shared::IMAGE_STRIPPED_NOTE),
                    "seq {index}: {text}"
                );
                assert!(
                    text.contains(&format!("ảnh {index}")),
                    "giữ caption: {text}"
                );
            } else {
                // Hai ảnh mới nhất: giữ nguyên payload + caption.
                assert!(
                    message.image.is_some(),
                    "ảnh seq {} phải giữ payload",
                    index + 1
                );
                assert_eq!(
                    message.text.as_deref(),
                    Some(format!("ảnh {index}").as_str())
                );
                assert_eq!(
                    message.image.as_ref().unwrap().data,
                    format!("payload-{index}")
                );
            }
        }

        // REST đọc lịch sử qua list_message_records — payload nguyên vẹn.
        let records = store.list_message_records(session, None, 0).await.unwrap();
        assert!(records.iter().all(|record| record.message.image.is_some()));
    }

    flow(&MemoryStore::new()).await;
    if let Some(pg) = super::pg::open().await {
        flow(&*pg).await;
    }
}
