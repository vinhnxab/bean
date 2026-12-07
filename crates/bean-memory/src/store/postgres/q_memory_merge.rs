//! Chính sách gộp điểm hybrid search (M34): merge FTS + vector, chuẩn hoá per-source,
//! cắt preview, sắp xếp theo điểm. Tách khỏi `q_memory_hybrid.rs` (trần dòng + ranh
//! giới nghiệp vụ riêng: truy vấn cosine vs chính sách hợp nhất kết quả).

use crate::store::{MEMORY_HIT_PREVIEW_CHARS, MEMORY_SEARCH_LIMIT, MemorySearchHit, MemorySource};

use super::q_memory_hybrid::MemoryCandidate;

/// Gộp FTS + vector, chuẩn hoá điểm **theo nguồn** (hợp đồng của
/// [`MemorySearchHit::score`]: `1.0` = liên quan nhất của nguồn đó) rồi cắt preview.
pub(super) fn merge_and_normalize(
    fts_candidates: Vec<MemoryCandidate>,
    memory_vectors: Vec<MemoryCandidate>,
    message_vectors: Vec<MemoryCandidate>,
) -> Vec<MemorySearchHit> {
    // Gộp memories: vector thắng khi trùng id (có điểm sim thật).
    let mut by_id: std::collections::HashMap<i64, MemoryCandidate> =
        std::collections::HashMap::new();
    let mut order: Vec<i64> = Vec::new();
    for candidate in memory_vectors.into_iter().chain(fts_candidates) {
        let id = candidate.id;
        if let std::collections::hash_map::Entry::Vacant(entry) = by_id.entry(id) {
            entry.insert(candidate);
            order.push(id);
        }
    }

    let memories: Vec<MemoryCandidate> = order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect();

    // Vector có đóng góp kết quả nào không? Quyết định điểm của hit FTS-only:
    // vector chạy mà không match được candidate nào ⇒ FTS là bằng chứng duy nhất,
    // giữ 1.0; vector có kết quả thì hit FTS-only (ghi nhớ chưa kịp nhúng) phải nằm
    // dưới mọi vector hit — 0.5 theo hợp đồng chuẩn hoá per-source.
    let vector_ran = memories.iter().any(|candidate| candidate.sim.is_some());

    let normalize = |candidates: &[MemoryCandidate]| -> Vec<MemorySearchHit> {
        let best = candidates
            .iter()
            .filter_map(|c| c.sim)
            .fold(f32::MIN, f32::max)
            .max(0.0);
        candidates
            .iter()
            .map(|c| {
                let score = match c.sim {
                    Some(sim) if best > 0.0 => sim / best,
                    // Vector bật nhưng cosine <= 0: vector hit xếp dưới best nhưng
                    // vẫn trên hit FTS-only (0.5).
                    Some(_) => 0.5,
                    // Vector tắt / lỗi ⇒ giữ hành vi M33: FTS hit đều 1.0.
                    None if !vector_ran => 1.0,
                    None => 0.5,
                };
                MemorySearchHit {
                    score,
                    text: c.text.clone(),
                    source: MemorySource::Memories,
                }
            })
            .collect()
    };

    let mut hits = normalize(&memories);
    if !message_vectors.is_empty() {
        let best = message_vectors
            .iter()
            .filter_map(|c| c.sim)
            .fold(f32::MIN, f32::max)
            .max(0.0);
        for candidate in &message_vectors {
            let score = match candidate.sim {
                Some(sim) if best > 0.0 => sim / best,
                Some(_) => 0.5,
                None => 1.0,
            };
            hits.push(MemorySearchHit {
                score,
                text: crate::store::shared::truncate_chars(
                    &candidate.text,
                    MEMORY_HIT_PREVIEW_CHARS,
                ),
                source: MemorySource::Message {
                    session_id: candidate.session_id,
                },
            });
        }
    }

    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits.truncate(MEMORY_SEARCH_LIMIT);
    hits
}

#[cfg(test)]
mod merge_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::{MemoryCandidate, merge_and_normalize};
    use crate::store::MemorySource;

    fn fts(id: i64, text: &str) -> MemoryCandidate {
        MemoryCandidate {
            id,
            session_id: 0,
            text: text.to_string(),
            sim: None,
        }
    }

    fn vec_hit(id: i64, text: &str, sim: f32) -> MemoryCandidate {
        MemoryCandidate {
            id,
            session_id: 0,
            text: text.to_string(),
            sim: Some(sim),
        }
    }

    /// Vector thắng khi trùng id: giữ điểm sim thật, không nhân đôi hit.
    #[test]
    fn vector_beats_fts_for_same_id() {
        let hits = merge_and_normalize(
            vec![fts(1, "bản FTS"), fts(2, "chỉ FTS")],
            vec![vec_hit(1, "bản vector", 0.9)],
            Vec::new(),
        );
        assert_eq!(hits.len(), 2, "id 1 trùng phải gộp thành một hit");
        assert_eq!(hits[0].text, "bản vector");
        assert_eq!(hits[0].score, 1.0, "best sim chuẩn hoá thành 1.0");
        // id 2 chỉ có FTS nhưng vector ĐÃ có kết quả ⇒ 0.5, dưới vector hit.
        assert_eq!(hits[1].text, "chỉ FTS");
        assert!((hits[1].score - 0.5).abs() < 1e-6);
    }

    /// Vector tắt (embedder None / lỗi / pgvector thiếu) ⇒ giữ hành vi M33:
    /// mọi FTS hit đều 1.0, đúng thứ tự FTS trả về.
    #[test]
    fn fts_only_keeps_full_score_without_vector() {
        let hits = merge_and_normalize(vec![fts(1, "một"), fts(2, "hai")], Vec::new(), Vec::new());
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().all(|hit| hit.score == 1.0));
        assert!(
            hits.iter()
                .all(|hit| matches!(hit.source, MemorySource::Memories))
        );
    }

    /// Hit message: preview cắt đúng trần, source mang session_id thật (không phải
    /// message id — lỗi từng gặp lúc viết lần đầu).
    #[test]
    fn message_hits_keep_session_and_preview() {
        let long = "x".repeat(600);
        let message = MemoryCandidate {
            id: 10,
            session_id: 77,
            text: long.clone(),
            sim: Some(0.8),
        };
        let hits = merge_and_normalize(Vec::new(), Vec::new(), vec![message]);
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].source,
            MemorySource::Message { session_id: 77 },
            "source phải mang session_id, không phải message id"
        );
        assert_eq!(
            hits[0].text.len(),
            super::MEMORY_HIT_PREVIEW_CHARS,
            "preview phải cắt đúng trần ký tự"
        );
    }

    /// Trần `MEMORY_SEARCH_LIMIT`: gộp xong phải cắt, không trả vô hạn hit.
    #[test]
    fn result_truncated_to_limit() {
        let fts_hits: Vec<MemoryCandidate> = (0..50).map(|i| fts(i, "hit")).collect();
        let hits = merge_and_normalize(fts_hits, Vec::new(), Vec::new());
        assert_eq!(hits.len(), super::MEMORY_SEARCH_LIMIT);
    }
}
