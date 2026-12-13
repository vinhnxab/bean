-- M37 Phase 3: hàng đợi bài đăng mạng xã hội (D35.10) — model kiểu Buffer/Hootsuite.
--
-- Một hàng = một bài đăng của một tài khoản trong sổ `social_accounts`. Vòng đời:
--   draft → (admin duyệt, D35.11) → queued → (runner đăng đúng giờ) → published
--                                                    ↘ lỗi đăng → failed → (duyệt lại) → queued
--
-- Runner (`run_post_queue_worker` trong bean-marketing) đăng các hàng
-- `status = 'queued' AND scheduled_at <= now` **không qua LLM**: duyệt bài là bước
-- ủy quyền một lần, không xác nhận từng bài lúc đăng.
--
-- `scheduled_at` được so sánh bằng TEXT (`<=`) nên bắt buộc canonical
-- `YYYY-MM-DDTHH:MM:SSZ` (giây, `Z`) — mọi nơi ghi phải qua
-- `bean_memory::canonical_utc`. Lệch format là so sai thứ tự im lặng.
--
-- Không có cột secret nào: token vẫn nằm trong `secrets.env` theo tài khoản.
--
-- Style khớp schema gốc (20250102_init.sql): BIGSERIAL, thời điểm TEXT RFC3339
-- UTC, FK CASCADE để xoá tài khoản kéo theo bài của nó.

CREATE TABLE IF NOT EXISTS social_posts (
  id BIGSERIAL PRIMARY KEY,
  account_id BIGINT NOT NULL REFERENCES social_accounts(id) ON DELETE CASCADE,
  text TEXT NOT NULL,                      -- nội dung bài đăng
  title TEXT NOT NULL DEFAULT '',          -- tiêu đề tuỳ chọn (rỗng = không gửi khi đăng)
  status TEXT NOT NULL DEFAULT 'draft',    -- draft | queued | published | failed
  scheduled_at TEXT NOT NULL,              -- giờ đăng canonical UTC (YYYY-MM-DDTHH:MM:SSZ)
  published_at TEXT,                       -- thời điểm đăng thật; NULL khi chưa đăng
  platform_post_id TEXT NOT NULL DEFAULT '', -- id bài trên nền tảng (best-effort từ phản hồi)
  response_body TEXT NOT NULL DEFAULT '',  -- phản hồi nền tảng lần đăng (đã cắt ~4000 ký tự)
  error TEXT NOT NULL DEFAULT '',          -- lỗi lần đăng cuối (đã cắt ~1000 ký tự)
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

-- Quét due của runner: WHERE status = 'queued' AND scheduled_at <= now.
CREATE INDEX IF NOT EXISTS social_posts_due ON social_posts (status, scheduled_at);
