-- M37 Phase 3b: gắn bài đăng vào phiên hội thoại để worker biết gửi thông báo
-- đăng thành công/thất bại về đúng kênh (Router::notify, mục 10 AGENTS.md).
--
-- `session_id` tham chiếu sessions.id (nullable: bài tạo trước khi có phiên, hay
-- tạo qua công cụ không mang session thì để NULL ⇒ không gửi thông báo).
-- `chat_id` là chat_id của phiên (đúng định dạng của từng kênh: web=uuid, telegram=id, cli=local).
-- Không có FK để tránh phức tạp khi session bị archive/xoá — worker chỉ bỏ qua
-- thông báo khi session không tra được.

ALTER TABLE social_posts ADD COLUMN session_id BIGINT;
ALTER TABLE social_posts ADD COLUMN chat_id TEXT;
