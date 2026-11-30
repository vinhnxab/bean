#!/bin/sh
# Bean swap + restart trên sandbox instabox (chạy qua `instabox exec`).
# Giả định layout: ~/bean/bean (binary), ~/bean/dist (UI), dist.tgz đẩy lên home hoặc ~/bean.
set -x
cd "$HOME/bean" || { echo FAIL_NO_BEAN_DIR; exit 1; }

# 1. Tìm dist.tgz vừa push
DTGZ=$(ls -t "$HOME/bean/dist.tgz" "$HOME/dist.tgz" 2>/dev/null | head -1)
[ -n "$DTGZ" ] || { echo FAIL_NO_DTGZ; exit 1; }
echo "DTGZ=$DTGZ"

# 2. Giải nén vào dist/ (tar chứa nội dung web/dist ở gốc, không có prefix)
rm -rf dist.old2
[ -d dist ] && cp -a dist dist.old2
rm -rf dist
mkdir dist
tar xzf "$DTGZ" -C dist || { echo FAIL_TAR; exit 1; }
[ -f dist/index.html ] || { echo FAIL_NO_INDEX; exit 1; }
ls dist | head -5

# 3. Binary mới phải đã ở ~/bean/bean với SHA đúng (orchestrator đã kiểm trước khi gọi)
sha256sum "$HOME/bean/bean" || exit 1

# 4. Restart giữ nguyên command line cũ (đọc từ /proc trước khi kill)
PID=$(pgrep -x bean | head -1)
if [ -n "$PID" ]; then
  tr '\0' ' ' < /proc/$PID/cmdline; echo
  ARGS=$(tr '\0' '\n' < /proc/$PID/cmdline | tail -n +2 | tr '\n' ' ')
else
  ARGS="--config $HOME/bean/bean.toml serve"
fi
echo "ARGS=$ARGS"
pkill -x bean 2>/dev/null
sleep 2
nohup "$HOME/bean/bean" $ARGS >> "$HOME/bean/bean.log" 2>&1 &

# 5. Health check (chờ bind, tối đa ~30s)
i=0; CODE=000
while [ $i -lt 15 ]; do
  CODE=$(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:7878/ 2>/dev/null)
  case "$CODE" in 200|401) break;; esac
  sleep 2; i=$((i+1))
done
echo "HTTP=$CODE"
case "$CODE" in
  200|401)
    echo SWAP_OK
    exit 0
    ;;
  *)
    echo HEALTH_BAD_ROLLBACK
    pkill -x bean 2>/dev/null
    sleep 1
    nohup "$HOME/bean/bean.prev" $ARGS >> "$HOME/bean/bean.log" 2>&1 &
    echo RESULT=FAIL reason=health-rolled-back
    exit 1
    ;;
esac
