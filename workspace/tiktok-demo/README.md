# Gói demo TikTok app review — Black Bean

Kịch bản quay + thẻ tiêu đề + clip video mẫu. Bean soạn và dựng clip; **quay màn hình là Vinh**.

## Files
- `card-01.mp4 … card-08.mp4` — thẻ tiêu đề 2s mỗi thẻ, chèn giữa các cảnh quay.
- `sample-video.mp4` — video 10s dùng làm nội dung đăng thử trong demo.
- `scenes/scene-1 … scene-11-posted.mp4` — các cảnh quay đã thực hiện (xem bảng dưới).
- `demo-tiktok-blackbean.mp4` — video hoàn chỉnh đã nối (2.6MB, ~2m56s, 1080p30).

## Checklist trước khi bấm ghi hình
1. Developer Portal → app: bật **Sandbox**; thêm sandbox user = TikTok account của Vinh.
2. Website URL khai báo trong portal = domain hiển thị trên address bar lúc quay.
   Redirect URI cũng cùng domain (sandbox cho phép callback riêng — dán đúng cái hiện ra).
3. App chỉ giữ 2 product: **Login Kit + Content Posting API**. Scopes trong portal
   = `user.info.basic,video.publish,video.upload` (đúng như Bean request). Scope/product thừa ⇒ xoá.
4. Terms of Service + Privacy Policy URL đã điền và mở được công khai.
5. Quay màn hình **1920x1080, 30fps** để nối mượt với các card.

## Kịch bản quay (8 cảnh + 8 card, tổng ~2m56s)

| # | Card | Cảnh quay | File | Thời lượng | Yêu cầu reviewer tương ứng |
|---|------|-----------|------|------------|---------------------------|
| 1 | Mở website Bean | Gõ domain Bean, trang chủ hiện | `scene-1.mp4` | 8s | Domain web trong video khớp Website URL |
| 2 | Đăng nhập admin | Đăng nhập Bean → trang Marketing | `scene-2.mp4` | 14s | "UI + user interactions rõ ràng" |
| 3 | Kết nối TikTok | Settings → Social Accounts → bấm **Kết nối TikTok**, dialog OAuth hiện | `scene-3.mp4` | 25s | Bắt đầu flow Login Kit |
| 4 | Consent TikTok (thật) | **Đã diễn ra trên màn hình noVNC** (bạn đăng nhập @blackbean1909, tick consent, bấm Authorize). Không ghi file riêng — luồng OAuth được đại diện bởi cảnh 3 + cảnh 5. | — | ~15s | Login Kit + scopes `user.info.basic,video.publish,video.upload` |
| 5 | Callback hoàn tất → Đã kết nối | Dán callback URL thật vào Bean → nút Complete → trạng thái TikTok: **Đã kết nối** | `scene-5b.mp4` | 25s | OAuth end-to-end |
| 6 | Soạn bài (M52 UX) | Chọn tài khoản tiktok → creator-info (nickname hiển thị) → file path → privacy **không default** (SELF_ONLY) → interaction → disclosure thương mại → declaration → Lưu nháp | `scene-9.mp4` | 50s | Content Posting API — soạn nội dung |
| 6b | UX TikTok chi tiết (bổ sung) | Dialog "Create post" full: privacy dropdown từ creator_info (không default), 3 checkbox interaction, toggle commercial + radio Your brand/Branded content, preview, notice xử lý vài phút, declaration. | `scene-8.mp4` | 45s | 7 thành phần UX bắt buộc của TikTok review |
| 7 | Duyệt & đăng thật | Bấm Approve → step-up mật khẩu → worker đẩy video lên TikTok sandbox → status **Published** | `scene-10-short.mp4` | 20s | Content Posting API — `/v2/post/publish/video/init/` |
| 8 | Kết quả trên Bean | Hàng đợi hiển thị status **Published** + publish_id | `scene-11-posted.mp4` | 20s | Kết quả thấy được trong hệ thống Bean |

**Lưu ý quan trọng về token:** access token TikTok sandbox sống **2 giờ** (refresh token luân phiên).
Nếu creator-info báo lỗi hoặc OAuth hết hạn, chạy lại
`node workspace/tiktok-demo/refresh-tiktok-token.js` (cập nhật token vào CẢ
`~/.bean-demo/secrets.env` và `~/.bean/secrets.env`), rồi quay lại từ bước dán callback.
Token hiện tại đã được lưu sau khi bạn hoàn tất consent lúc ~15:27.

## Môi trường quay tự động (M52)

- Instance demo Bean: `~/.local/bin/bean --config workspace/tiktok-demo/bean-demo.toml serve` — port **8899**,
  DB PostgreSQL riêng `bean_demo`, data dir `~/.bean-demo` (mật khẩu web: `DemoReview2026!`).
- Xvfb `:99` 1920x1080 + Chrome `--ozone-platform=x11 --remote-debugging-port=9222 --user-data-dir=/tmp/chrome-demo`.
- noVNC: `http://192.168.1.29:6080/vnc.html` (x11vnc :5999 → websockify :6080).
- Quay từng cảnh: `bash /tmp/record-pf.sh <scene> <giây>` (ffmpeg x11grab + `drive.js <scene>`).

## Dựng video hoàn chỉnh (đã làm)

```sh
cd workspace/tiktok-demo
: > list.txt
for pair in "card-01.mp4 scenes/scene-1.mp4" "card-02.mp4 scenes/scene-2.mp4" \
            "card-03.mp4 scenes/scene-3.mp4" "card-05.mp4 scenes/scene-5b.mp4" \
            "card-06.mp4 scenes/scene-9.mp4" "card-07.mp4 scenes/scene-10-short.mp4" \
            "card-08.mp4 scenes/scene-11-posted.mp4"; do
  set -- $pair
  echo "file '$1'" >> list.txt
  echo "file '$2'" >> list.txt
done
# cắt ngắn scene-10 (150s) xuống 20s đầu trước khi nối
ffmpeg -y -i scenes/scene-10.mp4 -t 20 -c copy scenes/scene-10-short.mp4

ffmpeg -y -f concat -safe 0 -i list.txt \
  -c:v libx264 -preset medium -crf 21 -pix_fmt yuv420p -profile:v main \
  -c:a aac -b:a 128k -movflags +faststart demo-tiktok-blackbean.mp4
```

## Kiểm tra trước khi upload
- Dung lượng ≤ 50 MB → nếu lố: tăng `-crf` (23→26) hoặc bỏ audio im lặng (`-an`).
- Không để lộ token/key/email trong khung hình (che hoặc crop trước).
- Mọi scope đã chọn trong portal đều xuất hiện rõ trong video — consent dialog là chỗ tốt nhất.
- Đủ end-to-end: mở app → login → kết nối TikTok → callback → soạn → duyệt → đăng → Published.
