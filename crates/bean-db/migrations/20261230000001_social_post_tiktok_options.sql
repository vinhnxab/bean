-- M52: UX TikTok Content Posting bắt buộc cho review app (D52.1).
--
-- Bài đăng TikTok là VIDEO POST qua Content Posting API v2 — muốn qua được
-- review của TikTok, app phải thể hiện đủ: chọn privacy_level (từ
-- creator_info, không hardcode), tắt/bật tương tác (comment/duet/stitch),
-- khai báo nội dung thương mại, và file video nguồn.
--
-- Hai cột mới của `social_posts`:
--   file_path       — đường dẫn video tương đối trong workspace (rỗng = text-only
--                     như trước; TikTok bắt buộc khác rỗng khi đăng).
--   tiktok_options  — lựa chọn hiển thị/ứng xử khi đăng TikTok, JSON object
--                     `{privacy_level, disable_comment, disable_duet,
--                     disable_stitch, brand_content_toggle,
--                     brand_content_commercially_third_party}`. `{}` = dùng
--                     mặc định an toàn (SELF_ONLY) như code cũ.
--
-- Token KHÔNG nằm ở đây — vẫn trong secrets.env theo tài khoản.
-- JSONB (không TEXT) để truy vấn/validate được ở tầng code; giá trị sai schema
-- bị từ chối lúc parse ở bean-marketing, không làm hỏng runner.

ALTER TABLE social_posts ADD COLUMN file_path TEXT NOT NULL DEFAULT '';
ALTER TABLE social_posts ADD COLUMN tiktok_options JSONB NOT NULL DEFAULT '{}';
