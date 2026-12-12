-- M37: sổ tài khoản mạng xã hội cho domain marketing — X, Facebook, TikTok, YouTube.
--
-- Một hàng = một tài khoản của Bean trên một nền tảng. Token truy cập **không**
-- nằm ở đây: cột `credential_env` chỉ là TÊN biến trong `secrets.env` (M29 — kho
-- secret duy nhất), tên được sinh ra lúc tạo tài khoản
-- (`BEAN_SOCIAL_<PLATFORM>_<ID>_TOKEN`). Nhờ vậy mất DB không lộ token, xoá
-- secrets.env vẫn biết mỗi tài khoản cần biến nào.
--
-- `endpoint` tuỳ chọn: đích đăng của tài khoản khi nền tảng không có preset
-- trong code (proxy/Zapier/own-gateway nhận JSON `{"<text_field>": ...}` với
-- `Authorization: Bearer <token>`). Nền tảng có preset (X, Facebook) thì
-- `marketing_publish` tự dùng endpoint chuẩn khi cột rỗng.
--
-- Style khớp schema gốc (20250102_init.sql): BIGSERIAL, thời điểm TEXT RFC3339
-- UTC, cờ bật/tắt INTEGER 0/1.

CREATE TABLE IF NOT EXISTS social_accounts (
  id BIGSERIAL PRIMARY KEY,
  platform TEXT NOT NULL,                  -- 'x' | 'facebook' | 'tiktok' | 'youtube'
  label TEXT NOT NULL,                     -- tên hiển thị, ví dụ "X chính thức"
  handle TEXT NOT NULL DEFAULT '',         -- @handle hoặc id trang/tài khoản
  credential_env TEXT NOT NULL UNIQUE,     -- tên biến token trong secrets.env
  endpoint TEXT NOT NULL DEFAULT '',       -- đích đăng riêng (tuỳ chọn)
  notes TEXT NOT NULL DEFAULT '',          -- ghi chú vận hành (không chứa secret)
  enabled INTEGER NOT NULL DEFAULT 1,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
