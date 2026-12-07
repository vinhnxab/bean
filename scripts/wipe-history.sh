#!/bin/sh
# Xoá toàn bộ lịch sử trò chuyện (sessions + messages) khỏi PostgreSQL của Bean (M33).
# Giữ nguyên: memories, audit log, skills, tasks, web_sessions (không phải đăng nhập lại).
#
# Cách dùng:
#   ./scripts/wipe-history.sh              # dùng data.dir mặc định ~/.bean
#   ./scripts/wipe-history.sh /path/.bean  # chỉ định data dir khác
#
# URL PostgreSQL đọc từ BEAN_PG_URL trong data.dir/secrets.env (không bao giờ in ra).
# Script tự: dừng Bean -> pg_dump backup -> xoá -> kiểm tra -> khởi động lại.
set -eu

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
DATA_DIR="${1:-$HOME/.bean}"
SECRETS="$DATA_DIR/secrets.env"

if [ ! -f "$SECRETS" ]; then
    echo "LỖI: không tìm thấy $SECRETS (BEAN_PG_URL nằm trong đó)" >&2
    exit 1
fi

# Nạp secret vào môi trường (set -a export mọi biến) — không echo giá trị nào.
set -a
. "$SECRETS"
set +a

if [ -z "${BEAN_PG_URL:-}" ]; then
    echo "LỖI: BEAN_PG_URL chưa đặt trong $SECRETS — không biết nối vào PostgreSQL nào" >&2
    exit 1
fi

echo "==> Dừng Bean (phải đóng pool trước khi xoá)..."
"$SCRIPT_DIR/beanctl" stop || true

BACKUP_DIR="$DATA_DIR/backups"
mkdir -p "$BACKUP_DIR"
BACKUP="$BACKUP_DIR/bean-pg-history.$(date +%Y%m%d-%H%M%S).sql"
echo "==> Backup sessions + messages (pg_dump) vào $BACKUP ..."
pg_dump "$BEAN_PG_URL" --table=sessions --table=messages > "$BACKUP"
chmod 600 "$BACKUP"

echo "==> Xoá sessions + messages (CASCADE dọn messages + confirm_log; task tách khỏi session)..."
psql "$BEAN_PG_URL" -v ON_ERROR_STOP=1 -q <<'SQL'
BEGIN;
-- scheduled_tasks.session_id là FK không CASCADE: đặt NULL trước để xoá session
-- không lỗi, task giữ nguyên prompt để chạy tiếp theo lịch.
UPDATE scheduled_tasks SET session_id = NULL WHERE session_id IS NOT NULL;
DELETE FROM messages;
DELETE FROM sessions;
COMMIT;
SQL

echo "==> Số dòng còn lại:"
psql "$BEAN_PG_URL" -t -A -c "SELECT 'sessions=' || COUNT(*) FROM sessions UNION ALL SELECT 'messages=' || COUNT(*) FROM messages UNION ALL SELECT 'confirm_log=' || COUNT(*) FROM confirm_log;"

echo "==> Khởi động lại Bean..."
"$SCRIPT_DIR/beanctl" start

echo "Xong. Lịch sử chat đã xoá sạch. Backup lưu tại: $BACKUP"
