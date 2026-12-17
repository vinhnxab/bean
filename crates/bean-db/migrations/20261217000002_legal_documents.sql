-- M42: sổ hồ sơ pháp lý (D39.x) — hợp đồng, giấy phép, biên bản; lưu trữ tối
-- thiểu 10 năm (NĐ 41/2018/NĐ-CP), KHÔNG có đường xoá: hết hiệu lực chỉ đánh
-- dấu trạng thái, bản ghi giữ nguyên.
--
-- Vòng đời: draft → active (duyệt bởi người thật, admin + step-up) →
-- expired (hết hạn) | terminated (chấm dứt trước hạn). Agent chỉ tạo được
-- draft; duyệt là hành động người dùng qua REST step-up (D39.3).
--
-- Style khớp schema gốc (fin_invoices của M41): BIGSERIAL, thời điểm TEXT
-- RFC3339 UTC, trạng thái TEXT CHECK.

CREATE TABLE IF NOT EXISTS legal_documents (
  id BIGSERIAL PRIMARY KEY,
  -- Loại hồ sơ: hợp đồng / giấy phép / biên bản / khác (mở qua cột `kind`,
  -- enum chặn giá trị lạ để báo cáo không lẫn).
  kind TEXT NOT NULL CHECK (kind IN ('contract','license','minutes','other')),
  title TEXT NOT NULL,                       -- tên văn bản, ví dụ 'Hợp đồng thuê văn phòng'
  number TEXT NOT NULL DEFAULT '',           -- số văn bản/hợp đồng (rỗng = chưa cấp số)
  counterparty TEXT NOT NULL DEFAULT '',     -- bên thứ hai (tên hoặc MST)
  signed_date TEXT NOT NULL DEFAULT '',      -- 'YYYY-MM-DD' (rỗng = chưa ký)
  effective_date TEXT NOT NULL DEFAULT '',   -- 'YYYY-MM-DD' (rỗng = hiệu lực từ ngày ký)
  expiry_date TEXT NOT NULL DEFAULT '',      -- 'YYYY-MM-DD' (rỗng = không xác định hạn)
  status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','active','expired','terminated')),
  file_path TEXT NOT NULL DEFAULT '',        -- đường dẫn file đính kèm TRONG workspace (không tuyệt đối)
  notes TEXT NOT NULL DEFAULT '',
  created_by TEXT NOT NULL DEFAULT '',       -- 'agent:s12' | 'web:admin' | ...
  approved_by TEXT NOT NULL DEFAULT '',
  approved_at TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS legal_documents_status ON legal_documents(status, kind);
