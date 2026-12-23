#!/bin/sh
# Orchestrator: chờ instabox cooldown hết rồi deploy Bean (binary 2703c8e — oauth token refresh + youtube resumable upload + dọn docs, 2026-12-23) lên sandbox "bean".
# Yêu cầu trước khi deploy: instance đã có PostgreSQL + pgvector và BEAN_PG_URL trong
# secrets.env (M33 xoá SQLite — binary PG-only sẽ không boot trên instance thiếu PG).
# Chạy nền bằng nohup; log đầy đủ ở /tmp/bean-instabox-deploy.log.
# Kết quả: dòng RESULT=OK / RESULT=FAIL ... ở cuối log + file marker /tmp/bean-instabox-deploy.done khi thành công.
LOG=/tmp/bean-instabox-deploy.log
# Quy tắc 6 (agents.md mục 0): key không hardcode — đọc từ env hoặc scripts/instabox.env
# (gitignored, 0600; file chứa key trần một dòng, không có prefix KEY=).
SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
KEY=${INSTABOX_API_KEY:-}
if [ -z "$KEY" ] && [ -f "$SCRIPT_DIR/instabox.env" ]; then
  KEY=$(head -n 1 "$SCRIPT_DIR/instabox.env" | tr -d '[:space:]')
fi
if [ -z "$KEY" ]; then
  echo "RESULT=FAIL reason=missing-key (dat INSTABOX_API_KEY hoac tao scripts/instabox.env)"
  exit 1
fi
SHA=b2d848123d8ace6fb7b79ab195fac8d79ed576e7d6ccad2e556ce1de22e1275f
# Cooldown cũ (2026-11-30) đã qua — đặt 0 để probe chạy ngay.
WAKE_EPOCH=0

exec >>"$LOG" 2>&1
echo "=== [$(date -u)] orchestrator start, wake_epoch=$WAKE_EPOCH ==="

# Chống chạy đè
mkdir /tmp/bean-instabox-deploy.lock 2>/dev/null || { echo "RESULT=FAIL reason=already-running"; exit 1; }
trap 'rmdir /tmp/bean-instabox-deploy.lock 2>/dev/null' EXIT

# Phase 0: chờ hết cooldown + buffer 4 phút
TARGET=$((WAKE_EPOCH + 240))
while [ "$(date -u +%s)" -lt "$TARGET" ]; do sleep 60; done
echo "=== [$(date -u)] hết buffer cooldown, bắt đầu probe sandbox ==="

# Bean trên sandbox nằm ở /data/home/bean-app (MACHINE.md: home là /data/home, không phải ~/bean như layout cũ)
APP=/data/home/bean-app

# Phase 1: probe tới khi với được sandbox (8 lần × 5 phút)
PROBE_OK=0; DIAG=""; i=1
while [ $i -le 8 ]; do
  DIAG=$(INSTABOX_API_KEY=$KEY npx -y instabox@latest exec bean -- "ls -la ~; echo ---BEAN_DIR---; ls -la $APP 2>/dev/null; echo ---PROC---; ps aux | grep [b]ean; echo ---SHA_OLD---; sha256sum $APP/bean 2>/dev/null" 2>&1)
  echo "--- probe $i [$(date -u)] ---"
  echo "$DIAG"
  case "$DIAG" in
    *machine_cooldown*) i=$((i+1)); sleep 300;;
    *) PROBE_OK=1; break;;
  esac
done
if [ "$PROBE_OK" -ne 1 ]; then echo "RESULT=FAIL reason=unreachable-or-cooldown-persists"; exit 1; fi
echo "$DIAG" > /tmp/bean-instabox-diag.txt

# Phase 2: backup binary + dist hiện tại TRƯỚC khi push (giữ đường lùi)
OUT=$(INSTABOX_API_KEY=$KEY npx -y instabox@latest exec bean -- "cd $APP && cp -a bean bean.prev && (cp -a dist dist.old || true) && echo BACKUP_OK" 2>&1)
echo "--- backup ---"; echo "$OUT"
case "$OUT" in *BACKUP_OK*) ;; *) echo "RESULT=FAIL reason=backup"; exit 1;; esac

# Phase 3: push binary + dist + swap script
echo "--- push binary [$(date -u)] ---"
if ! INSTABOX_API_KEY=$KEY npx -y instabox@latest push bean /tmp/bean-bin $APP/bean; then
  echo "RESULT=FAIL reason=push-bin"; exit 1
fi
echo "--- push dist [$(date -u)] ---"
if ! INSTABOX_API_KEY=$KEY npx -y instabox@latest push bean /tmp/bean-dist.tgz $APP/dist.tgz; then
  echo "RESULT=FAIL reason=push-dist"; exit 1
fi
echo "--- push swap script ---"
if ! INSTABOX_API_KEY=$KEY npx -y instabox@latest push bean scripts/instabox-swap.sh; then
  echo "RESULT=FAIL reason=push-swap"; exit 1
fi

# Phase 4: xác minh binary mới đã ở ~/bean/bean với SHA đúng, tìm chỗ đích của dist.tgz + swap.sh
OUT=$(INSTABOX_API_KEY=$KEY npx -y instabox@latest exec bean -- "sha256sum $APP/bean 2>/dev/null; echo ---FIND---; find ~ -maxdepth 2 -name dist.tgz 2>/dev/null; find ~ -maxdepth 2 -name instabox-swap.sh 2>/dev/null" 2>&1)
echo "--- verify [$(date -u)] ---"; echo "$OUT"
case "$OUT" in
  *$SHA*) echo "SHA khớp: binary mới đã vào $APP/bean";;
  *) echo "RESULT=FAIL reason=sha-mismatch"; exit 1;;
esac
SWAP_PATH=$(echo "$OUT" | grep -o '[^ ]*instabox-swap\.sh' | head -1)
if [ -z "$SWAP_PATH" ]; then echo "RESULT=FAIL reason=swap-script-not-found"; exit 1; fi

# Phase 5: swap dist + restart + health check (script trên sandbox tự rollback nếu health hỏng)
echo "--- swap + restart [$(date -u)] ---"
OUT=$(INSTABOX_API_KEY=$KEY npx -y instabox@latest exec bean -- "sh $SWAP_PATH" 2>&1)
echo "$OUT"
case "$OUT" in
  *SWAP_OK*)
    echo "RESULT=OK [$(date -u)]"
    touch /tmp/bean-instabox-deploy.done
    ;;
  *) echo "RESULT=FAIL reason=swap [$(date -u)]";;
esac
