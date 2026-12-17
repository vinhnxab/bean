-- M43: sổ CRM giai đoạn 1 — liên hệ + lượt tiếp xúc; KHÔNG có đường xoá:
-- liên hệ hết chăm sóc chỉ đánh dấu status = 'archived', lịch sử tiếp xúc
-- giữ nguyên gắn với liên hệ.
--
-- Style khớp schema gốc (legal_documents của M42): BIGSERIAL, thời điểm TEXT
-- RFC3339 UTC, trạng thái TEXT CHECK, ngày dạng 'YYYY-MM-DD' (rỗng = không có).

CREATE TABLE IF NOT EXISTS crm_contacts (
  id BIGSERIAL PRIMARY KEY,
  name TEXT NOT NULL,                        -- tên liên hệ, luôn có
  company TEXT NOT NULL DEFAULT '',          -- công ty/tổ chức (rỗng = cá nhân)
  email TEXT NOT NULL DEFAULT '',            -- email (rỗng = chưa có)
  phone TEXT NOT NULL DEFAULT '',            -- số điện thoại (rỗng = chưa có)
  status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','archived')),
  notes TEXT NOT NULL DEFAULT '',
  created_by TEXT NOT NULL DEFAULT '',       -- 'agent:s12' | 'web:admin' | ...
  created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS crm_contacts_status ON crm_contacts(status);

CREATE TABLE IF NOT EXISTS crm_touches (
  id BIGSERIAL PRIMARY KEY,
  contact_id BIGINT NOT NULL REFERENCES crm_contacts(id),
  summary TEXT NOT NULL,                     -- tóm tắt lượt tiếp xúc, luôn có
  next_action TEXT NOT NULL DEFAULT '',      -- việc cần làm tiếp (rỗng = không có)
  next_action_date TEXT NOT NULL DEFAULT '', -- 'YYYY-MM-DD' (rỗng = không có mốc)
  created_by TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL
);

-- Danh sách lượt tiếp xúc mới nhất trước (list_crm_touches).
CREATE INDEX IF NOT EXISTS crm_touches_contact ON crm_touches(contact_id, id DESC);

-- Followups đến hạn: chỉ những lượt có mốc việc tiếp theo mới được quét.
CREATE INDEX IF NOT EXISTS crm_touches_followup
  ON crm_touches(next_action_date) WHERE next_action_date <> '';
