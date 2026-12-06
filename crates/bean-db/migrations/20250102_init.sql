-- M32: Initial PostgreSQL schema migration
-- Chuyển từ SQLite sang PostgreSQL + pgvector

-- Enable extensions
CREATE EXTENSION IF NOT EXISTS "uuid-ossp";
CREATE EXTENSION IF NOT EXISTS "vector";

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
  updated_at TEXT NOT NULL,
  UNIQUE (channel, chat_id)
);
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
  created_at TEXT NOT NULL,
  embedding vector(1536) -- Default embedding dimension (thay đổi theo model)
);
CREATE INDEX idx_memories_fts ON memories USING gin(to_tsvector('english', text || ' ' || tags));
CREATE INDEX idx_memories_embedding ON memories USING ivfflat(embedding vector_cosine_ops) WITH (lists = 100);

-- Scheduled tasks
CREATE TABLE IF NOT EXISTS scheduled_tasks (
  id BIGSERIAL PRIMARY KEY,
  cron TEXT NOT NULL,
  prompt TEXT NOT NULL,
  channel TEXT NOT NULL,
  chat_id TEXT NOT NULL,
  allowed_tools JSONB NOT NULL DEFAULT '[]'::jsonb,  -- JSON array
  next_run TEXT NOT NULL,                            -- UTC
  enabled INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX idx_scheduled_tasks_next_run ON scheduled_tasks(next_run) WHERE enabled = 1;

-- Outbox (tin chủ động, thử lại sau)
CREATE TABLE IF NOT EXISTS outbox (
  id BIGSERIAL PRIMARY KEY,
  channel TEXT NOT NULL,
  chat_id TEXT NOT NULL,
  payload_json JSONB NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL
);

-- Web sessions (phiên đăng nhập UI)
CREATE TABLE IF NOT EXISTS web_sessions (
  token_hash BYTEA PRIMARY KEY,
  created_at TEXT NOT NULL,
  expires_at TEXT NOT NULL,
  last_seen TEXT NOT NULL
);

-- MCP clients state
CREATE TABLE IF NOT EXISTS mcp_clients (
  id BIGSERIAL PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  config JSONB NOT NULL,
  status TEXT NOT NULL DEFAULT 'disconnected', -- 'connected' | 'disconnected' | 'error'
  error_msg TEXT DEFAULT NULL,
  last_updated TEXT NOT NULL
);

-- Tool overrides
CREATE TABLE IF NOT EXISTS tool_overrides (
  id BIGSERIAL PRIMARY KEY,
  name TEXT NOT NULL,
  user_role TEXT NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1,
  UNIQUE (name, user_role)
);

-- Project allows (workspace-based access control)
CREATE TABLE IF NOT EXISTS project_allows (
  id BIGSERIAL PRIMARY KEY,
  project_id BIGINT NOT NULL,
  tool_name TEXT NOT NULL,
  user_role TEXT NOT NULL,
  allowed INTEGER NOT NULL DEFAULT 1,
  UNIQUE (project_id, tool_name, user_role)
);

-- Push subscriptions (web push notifications)
CREATE TABLE IF NOT EXISTS push_subscriptions (
  id BIGSERIAL PRIMARY KEY,
  user_id TEXT NOT NULL,
  endpoint TEXT NOT NULL,
  p256dh TEXT NOT NULL,
  auth_secret TEXT NOT NULL,
  created_at TEXT NOT NULL,
  UNIQUE (user_id, endpoint)
);

-- Confirm log (audit trail for confirmations)
CREATE TABLE IF NOT EXISTS confirm_log (
  id BIGSERIAL PRIMARY KEY,
  session_id BIGINT NOT NULL,
  confirm_id TEXT NOT NULL,
  tool_name TEXT NOT NULL,
  args_summary TEXT NOT NULL,
  user_decision TEXT NOT NULL, -- 'approved' | 'denied' | 'expired'
  user_id TEXT NOT NULL,
  created_at TEXT NOT NULL
);
CREATE INDEX idx_confirm_log_session ON confirm_log(session_id);

-- Usage tracking (token budget)
CREATE TABLE IF NOT EXISTS usage (
  id BIGSERIAL PRIMARY KEY,
  user_role TEXT NOT NULL,
  model TEXT NOT NULL,
  input_tokens BIGINT NOT NULL,
  output_tokens BIGINT NOT NULL,
  created_at TEXT NOT NULL
);
CREATE INDEX idx_usage_role_model_date ON usage(user_role, model, created_at DESC);

-- Work management (project, tasks, notes)
CREATE TABLE IF NOT EXISTS work_projects (
  id BIGSERIAL PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  description TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS work_tasks (
  id BIGSERIAL PRIMARY KEY,
  project_id BIGINT NOT NULL REFERENCES work_projects(id) ON DELETE CASCADE,
  title TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'open', -- 'open' | 'in_progress' | 'blocked' | 'done'
  priority INTEGER NOT NULL DEFAULT 2,  -- 0=urgent, 1=high, 2=normal, 3=low
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX idx_work_tasks_project_status ON work_tasks(project_id, status);

CREATE TABLE IF NOT EXISTS work_notes (
  id BIGSERIAL PRIMARY KEY,
  task_id BIGINT NOT NULL REFERENCES work_tasks(id) ON DELETE CASCADE,
  content TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
CREATE INDEX idx_work_notes_task ON work_notes(task_id);
