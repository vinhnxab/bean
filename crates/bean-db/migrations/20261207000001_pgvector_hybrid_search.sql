-- M34: pgvector — hybrid search semantic (D31.x trong docs/decisions.md).
--
-- Thêm cột `embedding vector(2048)` cho `messages` + `memories`, tìm exact cosine
-- (toán tử `<=>`). 2048 = số chiều của model mặc định
-- `nvidia/nemotron-3.5-embed-1b` (kiểm chứng thật qua NIM 2026-12-07);
-- `[embedding].dimensions` bị validate() chặn đúng giá trị này, đổi model khác
-- chiều cần migration mới.
--
-- Vì sao KHÔNG tạo index HNSW ở đây: pgvector giới hạn cột `vector` tối đa
-- 2000 chiều cho HNSW (lỗi thật "column cannot have more than 2000 dimensions
-- for hnsw index"), còn 2048 chiều của model là yêu cầu cứng. Ở quy mô cá nhân
-- (nghìn hàng) exact scan là đủ nhanh; khi dữ liệu lớn lên, đường nâng cấp là
-- index biểu thức trên `embedding::halfvec` (pgvector >= 0.7, tới 4000 chiều,
-- tìm gần đúng) — cần đổi cả cách cast trong truy vấn, để dành cho quyết định
-- riêng, không nhét vào migration nền tảng này.
--
-- Chỉ áp dụng khi extension `vector` CÀI ĐƯỢC trên cluster (package
-- postgresql-18-pgvector). Thiếu package là RAISE NOTICE + bỏ qua: hybrid search
-- là tính năng tối ưu, không phải điều kiện sống của Bean — store vẫn chạy FTS
-- thuần như M33 (D31.3). Runtime phát hiện cột bằng probe (information_schema),
-- không dựa vào lỗi.
--
-- File MỚI (không sửa 20250102_init.sql — sqlx ghi checksum; sửa file đã áp dụng
-- là vỡ `_sqlx_migrations`, lỗi thật đã ghi trong comment file đó).

DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_available_extensions WHERE name = 'vector') THEN
    RAISE NOTICE 'pgvector chưa cài trên cluster — hybrid search tắt, Bean chạy FTS thuần (D31.3)';
    RETURN;
  END IF;

  CREATE EXTENSION IF NOT EXISTS vector;

  ALTER TABLE messages ADD COLUMN IF NOT EXISTS embedding vector(2048);
  ALTER TABLE memories ADD COLUMN IF NOT EXISTS embedding vector(2048);
END $$;
