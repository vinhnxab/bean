-- M41: sổ kế toán (D38.x) — ghi sổ kép trung lập (hợp IFRS), danh mục mặc định
-- theo Thông tư 200, lưu trữ chứng từ theo NĐ 123/2020 + TT 78/2021.
--
-- Tiền tệ: mọi số tiền là số nguyên ở **đơn vị nhỏ nhất** của đồng tiền
-- (VND → đồng, exponent 0; USD → cent, exponent 2). Tỷ giá lưu `rate_scaled`
-- = tỷ giá × 10^4 (số nguyên, tránh NUMERIC/float). `amount_base_minor` luôn
-- ở tiền chức năng VND, **lưu cứng** ngay lúc tạo dòng sổ — sửa tỷ giá sau
-- này không đổi lại lịch sử (IAS 21, D38.2).
--
-- Vòng đời bút toán: draft → posted (duyệt bởi người thật) → locked (kỳ chốt).
-- Agent chỉ tạo được draft; duyệt là hành động người dùng qua REST step-up.
--
-- Style khớp schema gốc (20250102_init.sql, 20261212000001_social_accounts.sql):
-- BIGSERIAL, thời điểm TEXT RFC3339 UTC, cờ bật/tắt INTEGER 0/1.

CREATE TABLE IF NOT EXISTS fin_accounts (
  code TEXT PRIMARY KEY,                     -- số hiệu TK, ví dụ '111', '131'
  name TEXT NOT NULL,                        -- tên tài khoản
  kind TEXT NOT NULL CHECK (kind IN ('asset','liability','equity','revenue','expense')),
  parent_code TEXT NOT NULL DEFAULT '',      -- TK cấp trên (rỗng = cấp 1)
  ifrs_map TEXT NOT NULL DEFAULT '',         -- map sang chart IFRS, ví dụ 'Cash'
  active INTEGER NOT NULL DEFAULT 1,
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS fin_periods (
  period TEXT PRIMARY KEY,                   -- 'YYYY-MM'
  status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','closed'))
);

CREATE TABLE IF NOT EXISTS fin_fx_rates (
  currency TEXT NOT NULL,
  rate_date TEXT NOT NULL,                   -- 'YYYY-MM-DD' (ngày chứng từ)
  -- Số VND cho 1 đơn vị `currency`, nhân 10^4: 25410.1234 → 254101234.
  rate_scaled BIGINT NOT NULL CHECK (rate_scaled > 0),
  created_at TEXT NOT NULL,
  PRIMARY KEY (currency, rate_date)
);

CREATE TABLE IF NOT EXISTS fin_journal_entries (
  id BIGSERIAL PRIMARY KEY,
  entry_date TEXT NOT NULL,                  -- 'YYYY-MM-DD'
  period TEXT NOT NULL,                      -- 'YYYY-MM' suy từ entry_date
  description TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','posted')),
  created_by TEXT NOT NULL DEFAULT '',       -- 'agent:s12' | 'web:admin' | ...
  approved_by TEXT NOT NULL DEFAULT '',
  approved_at TEXT NOT NULL DEFAULT '',
  source TEXT NOT NULL DEFAULT '',           -- 'agent' | 'ui' | 'billing-cron' | ...
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS fin_journal_lines (
  id BIGSERIAL PRIMARY KEY,
  entry_id BIGINT NOT NULL REFERENCES fin_journal_entries(id) ON DELETE CASCADE,
  account_code TEXT NOT NULL REFERENCES fin_accounts(code),
  currency TEXT NOT NULL,
  amount_minor BIGINT NOT NULL CHECK (amount_minor > 0),
  side TEXT NOT NULL CHECK (side IN ('debit','credit')),
  -- Tỷ giá áp dụng lúc tạo (VND cho 1 đơn vị currency, ×10^4); VND dòng gốc
  -- là 10000 (= 1.0). Lưu cứng để amount_base_minor luôn tái lập được.
  rate_scaled BIGINT NOT NULL CHECK (rate_scaled > 0),
  amount_base_minor BIGINT NOT NULL CHECK (amount_base_minor > 0)
);

CREATE TABLE IF NOT EXISTS fin_invoices (
  id BIGSERIAL PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('buy','sell')),
  symbol TEXT NOT NULL,                      -- ký hiệu hóa đơn (NĐ 123/2020)
  number TEXT NOT NULL,                      -- số hóa đơn
  partner_tax_id TEXT NOT NULL,              -- MST đối tác (10 hoặc 13 số)
  partner_name TEXT NOT NULL DEFAULT '',
  issue_date TEXT NOT NULL,                  -- 'YYYY-MM-DD'
  currency TEXT NOT NULL,
  net_minor BIGINT NOT NULL CHECK (net_minor >= 0),
  vat_rate_pct INTEGER NOT NULL CHECK (vat_rate_pct IN (0,5,8,10)),
  vat_minor BIGINT NOT NULL CHECK (vat_minor >= 0),
  total_minor BIGINT NOT NULL CHECK (total_minor >= 0),
  due_date TEXT NOT NULL DEFAULT '',         -- 'YYYY-MM-DD' (rỗng = không ghi)
  status TEXT NOT NULL DEFAULT 'unpaid' CHECK (status IN ('unpaid','paid','void')),
  description TEXT NOT NULL DEFAULT '',
  created_by TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  -- Một hóa đơn chỉ nhập một lần: cặp (loại, ký hiệu, số) là định danh chứng từ.
  UNIQUE (kind, symbol, number)
);

CREATE TABLE IF NOT EXISTS fin_budgets (
  period TEXT NOT NULL,
  account_code TEXT NOT NULL REFERENCES fin_accounts(code),
  amount_base_minor BIGINT NOT NULL CHECK (amount_base_minor >= 0),
  PRIMARY KEY (period, account_code)
);
