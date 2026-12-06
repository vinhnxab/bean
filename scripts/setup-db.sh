#!/bin/bash
# Dựng cluster PostgreSQL **riêng của user** cho Bean (M32) — không cần Docker, không cần sudo.
#
# Vì sao: migrate SQLite → PostgreSQL (M32) cần một PG bền vững nằm trong data.dir
# (~/.bean) đúng triết lý repo. Cluster hệ thống (18/main, port 5432) thuộc user
# `postgres` — không tạo được role nếu không có sudo. Instance ad-hoc trong workspace
# (beanpress, port 5433) không bền. Nên: initdb tại ~/.bean/pg, port 5434.
#
# Chính sách xác thực:
#   - DB chính `bean`      → scram-sha-256, mật khẩu ngẫu nhiên nằm trong
#                            ~/.bean/secrets.env dưới khoá BEAN_PG_URL (0600).
#   - DB test `bean_test`  → trust trên 127.0.0.1 (dòng đầu của phần host) để
#                            contract test chạy không cần password.
# Script idempotent: chạy lại không mất dữ liệu, không đổi mật khẩu đã ghi.
#
# Secret: mật khẩu KHÔNG bao giờ được in ra terminal — chỉ ghi vào secrets.env.

set -euo pipefail

PGDATA="$HOME/.bean/pg"
PORT=5434
SECRETS="$HOME/.bean/secrets.env"

# 1. Tìm bin PostgreSQL (Ubuntu đóng gói theo /usr/lib/postgresql/<ver>/bin)
PGBIN=""
for dir in /usr/lib/postgresql/*/bin; do
  if [ -x "$dir/initdb" ]; then PGBIN="$dir"; fi
done
if [ -z "$PGBIN" ]; then
  echo "LỖI: không tìm thấy initdb — cài postgresql (apt install postgresql)" >&2
  exit 1
fi
echo "PostgreSQL bin: $PGBIN"

# 2. initdb nếu cluster chưa tồn tại
if [ ! -s "$PGDATA/PG_VERSION" ]; then
  echo "initdb tại $PGDATA ..."
  mkdir -p "$PGDATA"
  "$PGBIN/initdb" -D "$PGDATA" -U bean --auth-local=trust --auth-host=scram-sha-256 > /dev/null
else
  echo "Cluster đã tồn tại: $PGDATA"
fi

# 3. postgresql.conf: chỉ nghe loopback, port 5434, socket ở /tmp
if ! grep -q "^port = $PORT" "$PGDATA/postgresql.conf"; then
  cat >> "$PGDATA/postgresql.conf" <<EOF

# Bean (M32): user-owned cluster, loopback only
listen_addresses = '127.0.0.1'
port = $PORT
unix_socket_directories = '/tmp'
EOF
fi

# 4. pg_hba.conf: bean_test qua host trust (đặt TRƯỚC dòng host scram — first match wins)
if ! grep -qE "^host[[:space:]]+bean_test" "$PGDATA/pg_hba.conf"; then
  sed -i "0,/^host/s|^host|host    bean_test       bean            127.0.0.1/32            trust\nhost|" "$PGDATA/pg_hba.conf"
fi

# 5. Khởi động nếu chưa chạy
if ! "$PGBIN/pg_isready" -h 127.0.0.1 -p "$PORT" > /dev/null 2>&1; then
  echo "Khởi động cluster (port $PORT) ..."
  "$PGBIN/pg_ctl" -D "$PGDATA" -l "$PGDATA/server.log" start > /dev/null
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    "$PGBIN/pg_isready" -h 127.0.0.1 -p "$PORT" > /dev/null 2>&1 && break
    sleep 1
  done
fi
"$PGBIN/pg_isready" -h 127.0.0.1 -p "$PORT" > /dev/null
echo "Cluster đang chạy trên 127.0.0.1:$PORT"

PSQL=("$PGBIN/psql" -h /tmp -p "$PORT" -U bean -d postgres -v ON_ERROR_STOP=1 -qAt)

# 6. Mật khẩu + BEAN_PG_URL (chỉ đặt khi chưa có trong secrets.env)
if ! grep -q "^BEAN_PG_URL=" "$SECRETS" 2> /dev/null; then
  PW="$(openssl rand -hex 24)"
  "${PSQL[@]}" -c "ALTER USER bean PASSWORD '$PW'" > /dev/null
  umask 077
  printf '\nBEAN_PG_URL=postgresql://bean:%s@127.0.0.1:%s/bean\n' "$PW" "$PORT" >> "$SECRETS"
  unset PW
  echo "Đã ghi BEAN_PG_URL vào $SECRETS (mật khẩu không in ra)"
else
  echo "BEAN_PG_URL đã có trong $SECRETS — giữ nguyên"
fi

# 7. Tạo DB chính + DB test nếu thiếu
for DB in bean bean_test; do
  if [ "$("${PSQL[@]}" -tc "SELECT 1 FROM pg_database WHERE datname='$DB'")" != "1" ]; then
    "${PSQL[@]}" -c "CREATE DATABASE $DB" > /dev/null
    echo "Đã tạo database $DB"
  else
    echo "Database $DB đã tồn tại"
  fi
done

# 8. Smoke test DB test qua host trust (không password — an toàn để in)
"$PGBIN/psql" -h 127.0.0.1 -p "$PORT" -U bean -d bean_test -qAt -c "SELECT 'bean_test OK ' || version();" | cut -c1-60

# 9. (Best effort) systemd user unit để cluster tự lên lúc boot cùng bean.service
UNIT_DIR="$HOME/.config/systemd/user"
if command -v systemctl > /dev/null 2>&1 && mkdir -p "$UNIT_DIR" 2> /dev/null; then
  cat > "$UNIT_DIR/bean-pg.service" <<EOF
[Unit]
Description=Bean PostgreSQL cluster (user-owned, ~/.bean/pg)
Before=bean.service

[Service]
Type=oneshot
ExecStart=$PGBIN/pg_ctl -D %h/.bean/pg -l %h/.bean/pg/server.log start
ExecStop=$PGBIN/pg_ctl -D %h/.bean/pg stop
RemainAfterExit=yes

[Install]
WantedBy=default.target
EOF
  systemctl --user daemon-reload 2> /dev/null || true
  systemctl --user enable bean-pg.service 2> /dev/null \
    && echo "Đã enable systemd user unit: bean-pg.service" \
    || echo "(Không enable được systemd user unit — cluster tự start bằng pg_ctl)"
fi

echo "Xong. Bean dùng PostgreSQL qua khoá BEAN_PG_URL trong secrets.env."
