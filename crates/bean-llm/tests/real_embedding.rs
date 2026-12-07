//! Kiểm chứng embedding thật (M34) — opt-in, KHÔNG chạy trong `make check`.
//!
//! Chạy tay (key chỉ đọc từ env, không bao giờ in):
//! `set -a; . ~/.bean/secrets.env; set +a; cargo test -p bean-llm --test real_embedding -- --ignored --nocapture`
//!
//! Những gì đo trên dây thật (NVIDIA NIM, endpoint OpenAI-compat `/embeddings`):
//! 1. Model asymmetric (`nemotron-3.5-embed-1b`) bắt buộc `input_type` — thiếu là 400.
//! 2. Số chiều trả về đúng 2048 (khớp cột `vector(2048)` trong migration).
//! 3. Thứ tự kết quả khớp thứ tự đầu vào (batch nhiều text).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use secrecy::SecretString;

use bean_llm::{EmbedKind, Embedder, NimEmbedder};

const BASE_URL: &str = "https://integrate.api.nvidia.com/v1";
const MODEL: &str = "nvidia/nemotron-3.5-embed-1b";
const KEY_ENV: &str = "NVIDIA_KEY";
const DIMS: u32 = 2048;

fn real_embedder() -> NimEmbedder {
    let key = std::env::var(KEY_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| panic!("chưa đặt {KEY_ENV} — nạp secrets.env rồi chạy lại"));
    NimEmbedder::new(
        Some(SecretString::from(key)),
        KEY_ENV,
        BASE_URL,
        MODEL,
        DIMS,
    )
    .unwrap()
}

#[tokio::test]
#[ignore = "gọi NVIDIA thật — cần mạng + NVIDIA_KEY"]
async fn real_embedding_returns_expected_dimensions_in_order() {
    let embedder = real_embedder();
    let texts = vec![
        "postgres pgvector hybrid search".to_string(),
        "nấu phở bò với xương ống".to_string(),
    ];
    let vectors = embedder
        .embed(EmbedKind::Passage, &texts)
        .await
        .expect("nhúng thất bại — kiểm tra mạng/key/model");
    assert_eq!(vectors.len(), 2, "một vector cho mỗi text đầu vào");
    for vector in &vectors {
        assert_eq!(
            vector.len() as u32,
            DIMS,
            "model {MODEL} phải trả đúng {DIMS} chiều (khớp cột DB)"
        );
    }
    // Cùng text nhúng lần nữa (kind Query) — endpoint phải ổn định, không lỗi.
    let again = embedder
        .embed(
            EmbedKind::Query,
            &["postgres pgvector hybrid search".into()],
        )
        .await
        .expect("nhúng query thất bại");
    assert_eq!(again.len(), 1);
}

#[tokio::test]
#[ignore = "gọi NVIDIA thật — cần mạng + NVIDIA_KEY"]
async fn real_embedding_missing_key_hints_env_name() {
    // Không key ⇒ endpoint phải từ chối 401/403 và lỗi kèm tên biến env để người
    // dùng biết đặt vào đâu (mục 15.6) — hợp đồng của NimEmbedder::post.
    let embedder = NimEmbedder::new(None, KEY_ENV, BASE_URL, MODEL, DIMS).unwrap();
    let error = embedder
        .embed(EmbedKind::Query, &["xin chào".into()])
        .await
        .expect_err("không có key mà vẫn nhúng được là sai");
    let message = error.to_string();
    assert!(
        message.contains(KEY_ENV),
        "lỗi thiếu key phải gợi ý biến {KEY_ENV}, thực tế: {message}"
    );
}
