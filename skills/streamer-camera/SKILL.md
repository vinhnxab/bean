---
name: streamer-camera
description: Dùng khi người dùng muốn xem camera (mở camera, xem camera an ninh, streamer, RTSP). Kiểm tra, khởi động dịch vụ Bean Streamer rồi mở trang Camera trong UI Bean.
---
# Xem camera qua Bean Streamer

Quy trình chuẩn khi người dùng xin xem camera:

1. Gọi tool `streamer_status` (Safe — không cần xác nhận). Đọc phần đầu output:
   - `Unit systemd --user: ... / active` **và** có dòng `LISTEN ...:8765` ⇒ dịch vụ đang chạy.
   - `inactive` hoặc không có dòng port ⇒ đang dừng.
2. Nếu đang dừng: gọi `streamer_control` với `{"action": "start"}`. Tool này mức
   Confirm — người dùng sẽ thấy thẻ xác nhận, đó là bình thường, đừng né tránh hay
   tự lung tung cách khác.
3. Gọi lại `streamer_status` xác nhận port 8765 đang LISTEN.
4. Dẫn người dùng tới **trang Camera trong Bean UI** (menu trái, mục "Camera",
   `/camera`) rồi bấm "Xem camera" — signaling đi qua Bean nên dùng đúng phiên
   đăng nhập, xem được cả từ điện thoại trong LAN. Nếu người dùng đang ở ngoài
   Bean UI mới hướng dẫn mở http://127.0.0.1:8765/ trên chính máy chủ. Không dán
   link hay ảnh camera vào chat.

## Lỗi thường gặp

- **`409 session_active`**: đã có một người xem — streamer chỉ phục vụ đúng một
  peer. Báo người dùng: ai đang xem cần đóng tab trước.
- **`501` chưa cấu hình camera**: env file `~/.config/bean-streamer/env` thiếu
  `BEAN_STREAMER_RTSP_URL` — báo người dùng điền rồi `restart`.
- **Kẹt "connecting" / lỗi đăng nhập camera**: thường do mật khẩu camera sai
  trong env file. Người dùng tự sửa env rồi `streamer_control` với
  `{"action": "restart"}`.
- Đang chạy mà nghi lỗi: `streamer_status` với `{"logs": 100}` để kèm log journald.

## Ranh giới

- Chỉ start/stop/restart khi có yêu cầu; không stop/restart khi người dùng đang
  xem. Restart chỉ cần sau khi sửa env hoặc cài binary mới.
- Mật khẩu camera nằm trong `~/.config/bean-streamer/env` (0600) — không bao giờ
  đọc, in hay đưa vào câu trả lời, log.
- Trang Camera của Bean xem được từ mọi thiết bị đăng nhập Bean trong LAN —
  signaling qua Bean (có xác thực), video P2P trong LAN. Từ ngoài LAN (instabox)
  **không** xem được hình: relay trả candidate nội bộ, trình duyệt không nối được
  — báo người dùng rõ, đừng thử lặp lại.
- Muốn mở trang gốc của relay thì chỉ làm trên máy chủ: trang web **không có xác
  thực**, không mở ra Internet.
- Hai tool này chỉ hiện với role có tag `streamer-control` (admin, it-security,
  security-scan). Role khác không thấy — đừng hứa điều khiển camera với họ.
