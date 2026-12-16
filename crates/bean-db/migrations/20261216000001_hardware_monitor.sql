-- M39: giám sát phần cứng máy đang chạy Bean — lịch sử số liệu + sự kiện cảnh báo.
--
-- hw_samples: một hàng = một mẫu đo (CPU/RAM/đĩa/mạng/GPU/nguồn/dịch vụ). Số liệu
-- đã chuẩn hoá nằm trọn trong `metrics` (JSONB) — mẫu đo là bản ghi ghi-một-lần
-- đọc-nhiều, không cần cột riêng cho từng nguồn; thêm nguồn mới không cần migration.
-- Retention (mặc định 168 giờ) do sampler của bean-hardware dọn định kỳ.
--
-- hw_alert_events: một hàng = một chuyển trạng thái của rule cảnh báo
-- (ok→pending→firing→ok) hoặc sự kiện "mất dữ liệu cảm biến". Trạng thái firing
-- khôi phục từ bảng này khi restart để không báo lại ngay (D36.x).
--
-- Style khớp schema gốc (20250102_init.sql, 20261212000001_social_accounts.sql):
-- BIGSERIAL, thời điểm TEXT RFC3339 UTC, không khoá ngoài.

CREATE TABLE IF NOT EXISTS hw_samples (
  id BIGSERIAL PRIMARY KEY,
  taken_at TEXT NOT NULL,                  -- RFC3339 UTC
  metrics JSONB NOT NULL                   -- snapshot đã chuẩn hoá (mỗi nhóm có available/reason)
);

CREATE INDEX IF NOT EXISTS hw_samples_taken_at_idx ON hw_samples (taken_at DESC);

CREATE TABLE IF NOT EXISTS hw_alert_events (
  id BIGSERIAL PRIMARY KEY,
  rule_key TEXT NOT NULL,                  -- "metric:scope:op" (HardwareAlertRule::rule_key)
  state TEXT NOT NULL,                     -- 'firing' | 'resolved' | 'data_lost'
  value DOUBLE PRECISION,                  -- NULL khi state = 'data_lost'
  severity TEXT NOT NULL,                  -- 'low' | 'medium' | 'high'
  message TEXT NOT NULL DEFAULT '',        -- nội dung whitelist đã redact (không serial/đường dẫn)
  at TEXT NOT NULL                         -- RFC3339 UTC
);

CREATE INDEX IF NOT EXISTS hw_alert_events_at_idx ON hw_alert_events (at DESC);
CREATE INDEX IF NOT EXISTS hw_alert_events_rule_idx ON hw_alert_events (rule_key, at DESC);
