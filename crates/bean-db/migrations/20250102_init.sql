-- M32: Initial PostgreSQL schema migration
-- Chuyển từ SQLite sang PostgreSQL.
--
-- pgvector tạm hoãn: extension `vector` chưa cài được trên host (cần sudo apt
-- install postgresql-18-pgvector). Cột `embedding vector(1536)` + index ivfflat
-- sẽ thêm bằng MIGRATION MỚI khi cài được — không sửa lại file này (sqlx ghi
-- checksum; sửa file đã áp dụng là vỡ `_sqlx_migrations`).

-- Sessions table
CREATE TABLE IF NOT EXISTS sessions (
  id BIGSERIAL PRIMARY KEY,
  channel TEXT NOT NULL,              -- 'web' | 'telegram' | 'cli' | ...
  chat_id TEXT NOT NULL,              -- web: uuid mỗi hội thoại; telegram: id chat; cli: 'local'
  user_id TEXT NOT NULL DEFAULT '',   -- M32: identity của người tạo phiên
  title TEXT NOT NULL DEFAULT '',     -- tiêu đề hiển thị trong UI (tự sinh từ tin đầu)
  archived INTEGER NOT NULL DEFAULT 0,
  summary TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,           -- RFC3339 UTC
  updated_at TEXT NOT NULL
);
-- KHÔNG UNIQUE (channel, chat_id): /new archive phiên cũ rồi tạo phiên mới,
-- nhiều hàng cùng (channel, chat_id) là hợp lệ — đúng spec 8.1 (chỉ index).
CREATE INDEX idx_sessions_chat ON sessions(channel, chat_id, archived);

-- Messages table
CREATE TABLE IF NOT EXISTS messages (
  id BIGSERIAL PRIMARY KEY,
  session_id BIGINT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  seq BIGINT NOT NULL,
  role TEXT NOT NULL,
  content_json JSONB NOT NULL,        -- Message serialize
  text_for_search TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  UNIQUE (session_id, seq)
);
CREATE INDEX idx_messages_session ON messages(session_id);

-- Full-text search index
CREATE INDEX idx_messages_fts ON messages USING gin(to_tsvector('english', text_for_search));

-- Memories table
CREATE TABLE IF NOT EXISTS memories (
  id BIGSERIAL PRIMARY KEY,
  text TEXT NOT NULL,
  tags TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL
);
CREATE INDEX idx_memories_fts ON memories USING gin(to_tsvector('english', text || ' ' || tags));

-- Scheduled tasks — mirror sqlite migration v4: `session_id` giữ ngữ cảnh phiên để
-- scheduler chạy task đúng nơi (scheduler.rs đọc claimed.session_id), `last_status`
-- chặn task đang 'running' bị claim lại, `claim_task` dùng `next_run` làm khoá lạc
-- quan (optimistic lock) nên phải giữ kiểu TEXT RFC3339 y sqlite.
CREATE TABLE IF NOT EXISTS scheduled_tasks (
  id BIGSERIAL PRIMARY KEY,
  cron TEXT NOT NULL,
  prompt TEXT NOT NULL,
  session_id BIGINT REFERENCES sessions(id),
  channel TEXT NOT NULL,
  chat_id TEXT NOT NULL,
  allowed_tools JSONB NOT NULL DEFAULT '[]'::jsonb,  -- JSON array
  next_run TEXT NOT NULL,                            -- UTC
  enabled INTEGER NOT NULL DEFAULT 1,
  created_at TEXT NOT NULL DEFAULT '',
  last_run_at TEXT,
  last_status TEXT NOT NULL DEFAULT 'pending'
);
CREATE INDEX idx_scheduled_tasks_next_run ON scheduled_tasks(next_run) WHERE enabled = 1;
CREATE INDEX idx_scheduled_tasks_due ON scheduled_tasks(enabled, next_run, id);

-- Outbox (tin chủ động, thử lại sau) — mirror sqlite/schema.rs: `next_attempt_at`
-- quyết định lượt gửi lại (due khi <= now), `last_error` phục vụ điều tra (giới hạn
-- 1000 ký tự ở tầng code, xem sqlite q_memory_outbox.rs).
CREATE TABLE IF NOT EXISTS outbox (
  id BIGSERIAL PRIMARY KEY,
  channel TEXT NOT NULL,
  chat_id TEXT NOT NULL,
  payload_json JSONB NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0,
  next_attempt_at TEXT NOT NULL,
  last_error TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL
);

-- Web sessions (phiên đăng nhập UI) — mirror sqlite/schema.rs: `user_id` xác định
-- identity của phiên (mục 15.7, M32 multi-user); DEFAULT giữ tương thích dữ liệu cũ.
CREATE TABLE IF NOT EXISTS web_sessions (
  token_hash BYTEA PRIMARY KEY,
  user_id TEXT NOT NULL DEFAULT 'web:admin',
  created_at TEXT NOT NULL,
  expires_at TEXT NOT NULL,
  last_seen TEXT NOT NULL
);

-- MCP clients (M25): chỉ lưu HASH token (không lưu token thô), `expires_at` rỗng
-- ⇒ không hết hạn. Mirror sqlite/schema.rs — `token_hash` là khoá chính.
CREATE TABLE IF NOT EXISTS mcp_clients (
  token_hash TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  role TEXT NOT NULL,
  created_at TEXT NOT NULL,
  expires_at TEXT NOT NULL DEFAULT ''
);

-- Runtime bật/tắt tool qua UI. Hàng tồn tại = override 2 chiều (v8), cột `enabled`
-- 0/1 quyết định và **thắng** seed từ `[tools].enabled`. Mirror sqlite/schema.rs.
CREATE TABLE IF NOT EXISTS tool_overrides (
  name TEXT PRIMARY KEY,
  enabled INTEGER NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL,
  updated_by TEXT NOT NULL DEFAULT ''
);

-- D32: 'Luôn cho phép (project)' — tool `Confirm` được duyệt bền vững theo project;
-- sống qua restart, chia sẻ cho mọi user/agent con cùng project. Mirror sqlite/schema.rs.
CREATE TABLE IF NOT EXISTS project_tool_allows (
  project TEXT NOT NULL,
  tool TEXT NOT NULL,
  created_at TEXT NOT NULL,
  created_by TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (project, tool)
);

-- Web Push (VAPID): subscription trình duyệt đăng ký nhận thông báo; endpoint là
-- khoá chính (đăng ký lại = cập nhật key), `failure_count` là trạng thái server.
-- Mirror sqlite migration v9 — không index thêm (full scan rẻ, hàng chục hàng).
CREATE TABLE IF NOT EXISTS push_subscriptions (
  endpoint TEXT PRIMARY KEY,
  p256dh TEXT NOT NULL,
  auth TEXT NOT NULL,
  user_agent TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  failure_count BIGINT NOT NULL DEFAULT 0
);

-- S4: lịch sử quyết định xác nhận gắn với phiên — UI render lại thẻ confirm đã
-- chốt từ REST thay vì trạng thái WS (pitfall 16). `confirm_id` UNIQUE: lần ghi
-- đầu thắng, khớp quy tắc "ai phản hồi đầu tiên thắng" của registry.
-- Mirror sqlite/schema.rs (có run_id/risk/prompt/outcome/decided_by/role/resolved_at).
CREATE TABLE IF NOT EXISTS confirm_log (
  id BIGSERIAL PRIMARY KEY,
  session_id BIGINT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  run_id TEXT NOT NULL DEFAULT '',
  confirm_id TEXT NOT NULL UNIQUE,
  tool TEXT NOT NULL DEFAULT '',
  risk TEXT NOT NULL DEFAULT 'confirm',
  prompt TEXT NOT NULL,
  outcome TEXT NOT NULL,
  decided_by TEXT NOT NULL DEFAULT '',
  role TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  resolved_at TEXT NOT NULL
);
CREATE INDEX idx_confirm_log_session ON confirm_log(session_id, resolved_at);

-- Usage tracking (token budget) — gộp 3 bảng sqlite (usage, usage_by_role,
-- usage_by_model) thành 1 bảng: hàng tổng dùng sentinel ('default','default'),
-- hàng theo role dùng model='default', hàng theo model dùng user_role='default'.
-- UNIQUE bắt buộc cho ON CONFLICT cộng dồn, đồng thời đảm bảo `usage(day)` chỉ
-- SUM hàng sentinel (tránh đếm 3 lần); UNIQUE đã tạo index thay cho index riêng.
CREATE TABLE IF NOT EXISTS usage (
  id BIGSERIAL PRIMARY KEY,
  user_role TEXT NOT NULL,
  model TEXT NOT NULL,
  input_tokens BIGINT NOT NULL,
  output_tokens BIGINT NOT NULL,
  created_at TEXT NOT NULL,
  UNIQUE (user_role, model, created_at)
);

-- Work management (project, tasks, notes)
-- Bean World (Project → Task → Note) — mirror nguyên vẹn schema sqlite (migration
-- v10): `priority` là TEXT ('urgent'|'high'|'normal'|'low') chứ không phải số, task
-- có `notes`/`assignee`/`created_by`/`done_at`, note có `author`/`text`. Hai bản
-- cài đặt dùng chung trait WorkStore nên schema phải khớp từng cột.
CREATE TABLE IF NOT EXISTS work_projects (
  id BIGSERIAL PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  description TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'active', -- 'active' | 'archived'
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS work_tasks (
  id BIGSERIAL PRIMARY KEY,
  project_id BIGINT NOT NULL REFERENCES work_projects(id) ON DELETE CASCADE,
  title TEXT NOT NULL,
  notes TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'open', -- 'open' | 'in_progress' | 'blocked' | 'done'
  priority TEXT NOT NULL DEFAULT 'normal',
  assignee TEXT NOT NULL DEFAULT '',
  created_by TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  done_at TEXT
);
CREATE INDEX idx_work_tasks_project_status ON work_tasks(project_id, status);

CREATE TABLE IF NOT EXISTS work_notes (
  id BIGSERIAL PRIMARY KEY,
  task_id BIGINT NOT NULL REFERENCES work_tasks(id) ON DELETE CASCADE,
  author TEXT NOT NULL DEFAULT '',
  text TEXT NOT NULL,
  created_at TEXT NOT NULL
);
CREATE INDEX idx_work_notes_task ON work_notes(task_id, id);
