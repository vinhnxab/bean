# Bean Streamer

Project Rust độc lập, một trường hợp hẹp duy nhất: relay **nhiều camera RTSP (H.264 + audio khi camera có)** tới trình duyệt qua WebRTC — mỗi camera một phiên độc lập (D33.10–D33.13). Đây không phải bản tái tạo GStreamer và không nhằm hỗ trợ mọi giao thức, codec hay pipeline media.

Phạm vi (cứng): N camera từ `cameras.toml` (mỗi camera **1 peer**, các camera khác nhau xem song song), RTP interleaved TCP, video H.264 + audio G.711/Opus pass-through hoặc AAC→PCMA transcode (D33.9), RTSP on-demand. Không gồm PTZ, ghi hình, nhiều người xem cùng một camera, NVR/nhận diện (Option C — cửa mở rộng, chưa làm), TURN, rtsps/TLS hay relay ra Internet.

## Đa camera — `cameras.toml`

Nguồn chân lý camera là `~/.config/bean-streamer/cameras.toml` (đối số `--cameras-file`), **không phải** bean.toml (D33.10):

```toml
[[cameras]]
id = "cong"
name = "Camera cổng"
url = "rtsp://192.168.1.16:554/live"
username = "operator"
password_env = "CAMERA_PW_CONG"   # chỉ tên biến — giá trị nằm trong env file 0600

[[cameras]]
id = "san"
name = "Camera sân"
url = "rtsp://100.101.102.103:554/stream1"   # camera qua Tailscale (CGNAT 100.64/10 được phép)
username = "viewer"
password_env = "CAMERA_PW_SAN"
```

Quy tắc: `id` kebab-case duy nhất, `url` phải là `rtsp://` và host là IP
private/loopback/CGNAT (IP public bị từ chối lúc khởi động). File thiếu/rỗng/sai
cú pháp ⇒ relay rơi về legacy `--rtsp-url` một camera (warn trong log — D33.12).
Offer không mang `camera` ⇒ camera đầu tiên; camera lạ ⇒ `404 camera_not_found`;
không camera nào cấu hình ⇒ `501` như cũ. `GET /api/cameras` trả danh sách
(id, name, active) cho bean proxy ra UI.

## Kiến trúc

```
Camera RTSP ──TCP──▶ rtsp_client ──RTP──▶ h264 (depacketize → Annex-B) ──▶ session pump ──▶ webrtc track ──▶ Browser
                                   └──RTP──▶ audio (AAC→PCMA / pass-through) ──┘
```

- `src/main.rs`: HTTP server Axum cổng 8765 (mặc định `127.0.0.1`). `POST /api/offer` nhận SDP offer, trả SDP answer; khóa **một session mỗi camera** (offer thứ hai cho cùng camera nhận `409`, camera khác vẫn xem được — D33.11). Không có camera nào cấu hình ⇒ endpoint trả `501` fail-closed; camera lạ ⇒ `404 camera_not_found`. `GET /api/cameras` trả danh sách camera.
- `src/cameras.rs`: parse/validate `cameras.toml` (id kebab-case duy nhất, URL `rtsp://`, `password_env` chỉ là tên biến) + resolve camera, fallback về legacy khi file thiếu/rỗng (D33.12).
- `src/rtsp.rs`: parse URL `rtsp://` (từ chối `rtsps://` và URL có username/password) + guardrail IP private/loopback/CGNAT 100.64/10 (Tailscale — D33.13).
- `src/rtsp_client.rs`: RTSP 1.0 async — `OPTIONS → DESCRIBE (SDP) → SETUP video (interleaved=0-1) → SETUP audio (interleaved=2-3, best-effort — lỗi chỉ giảm về video-only) → PLAY`; đọc frame interleaved `$<ch:1><len:2>` cùng socket; **Digest MD5 (qop=auth) và Basic auth**; credential qua `CredentialSource` — chuẩn bị sẵn lúc startup (`--password-env`) hoặc prompt ẩn per-challenge; tách reader task riêng **không bao giờ bị cancel giữa chừng frame** (tránh desync stream).
- `src/rtp_h264.rs`: parser RTP v2 (CSRC/extension/padding) + phân loại H.264 single-NAL/FU-A.
- `src/audio.rs`: parser `m=audio` của SDP camera (ưu tiên **Opus > PCMA > PCMU** pass-through; **AAC/MPEG4-GENERIC** transcode) + ingest audio: AAC decode **thuần Rust** bằng symphonia (AU RFC 3640) → downmix mono → linear resample về 8 kHz → a-law G.711 (bảng đối chiếu Sun g711.c). Audio **best-effort**: mọi lỗi chỉ warn + drop packet, không bao giờ làm chết stream video.
- `src/h264.rs`: depacketizer stateful per-SSRC — ráp FU-A, gom access unit theo timestamp/marker, cache SPS/PPS và chèn trước IDR khi thiếu (output Annex-B, tương thích `H264Payloader` của webrtc-rs); seq gap ⇒ bỏ fragment/frame dở.
- `src/webrtc.rs`: tạo peer connection + track `video/h264 clock 90000` + track audio (PCMA/PCMU/Opus) **luôn có khi browser offer m=audio** — camera không có audio thì track im lặng, SDP vẫn hợp lệ; answer non-trickle (đợi ICE gathering xong mới trả SDP); **mDNS tắt hẳn** (`MulticastDnsMode::Disabled` — server không resolve candidate `.local` của Chrome, connection đi qua prflx; resolve qua mDNS nội bộ từng làm ICE agent kẹt vòng lặp `discard success message` vì source-IP lệch); **watchdog 45s** — peer chưa Connected thì đóng pc, nhả slot và log ICE state cuối (tránh pc zombie giữ slot vĩnh viễn khi browser biến mất mà không có pair nào để ICE chuyển Failed).
- `src/session.rs`: pump RTP → depacketize → `write_sample` (duration từ delta timestamp 90kHz); audio qua `AudioPump` (duration = 125 µs/byte PCMA hoặc delta timestamp theo clock rate của camera), keepalive RTSP theo `timeout` của camera (mặc định 25s), teardown khi browser ngắt.
- `web/index.html`: trang tạo offer bằng RTCPeerConnection của browser, POST lên server, hiển thị trạng thái/lỗi.

## Chạy

```sh
cargo run
```

Mở `http://127.0.0.1:8765/`. Chưa cấu hình camera: endpoint trả 501 có chủ ý.

Với camera thật (chỉ private/loopback/CGNAT; host trỏ ra public sẽ bị từ chối lúc khởi động):

```sh
cargo run -- --rtsp-url rtsp://192.168.1.20/live --username operator --password-env CAMERA_PW
# hoặc nhiều camera:
cargo run -- --cameras-file ~/.config/bean-streamer/cameras.toml
```

Mật khẩu camera đọc **một lần lúc startup** từ biến môi trường khai báo qua `--password-env` (biến rỗng/chưa đặt ⇒ cảnh báo và rơi về prompt per-challenge; thông tin đăng nhập không bao giờ nằm trong URL, log hay `Debug` output). Không có flag ⇒ hỏi mật khẩu **ẩn ký tự** một lần lúc startup (Enter để bỏ qua).

**Vì sao phải có `--password-env` cho chạy thật:** camera thách thức auth **mỗi kết nối RTSP mới**, và prompt per-challenge xảy ra **giữa lúc đang xử lý `POST /api/offer`** — browser không nhận answer cho tới khi bạn gõ xong, ICE chết vì đói sau 25–30s (đúng lỗi "connecting" kẹt mãi). Chạy tự động (systemd) thì không có tty, prompt cũng không tồn tại. Với camera không cần mật khẩu, prompt lúc startup Enter để bỏ qua là đủ.

Bind LAN phải chọn rõ:

```sh
cargo run -- --listen 0.0.0.0 --allow-lan
```

Lệnh này phát cảnh báo. Endpoint chưa có xác thực, vì vậy chỉ dùng mạng LAN tin cậy; **không mở cổng ra Internet**.

Đổi cổng HTTP khi 8765 bị chiếm (chạy thử nghiệm song song với instance chính):

```sh
cargo run -- --port 8766
```

## Chạy như dịch vụ systemd — `streamerctl`

Chạy tự động, tự restart khi lỗi, sống sót khi đóng terminal — do `systemd --user` làm supervisor duy nhất:

```sh
scripts/streamerctl install     # build release + cài binary, unit, env mẫu (0600)
scripts/streamerctl start       # khởi động
scripts/streamerctl status      # trạng thái unit + tiến trình + port
scripts/streamerctl logs        # journalctl --user -u bean-streamer (mặc định -n 200)
scripts/streamerctl logs -f     # bám log
scripts/streamerctl restart     # sau khi cài binary mới (đã build lại)
scripts/streamerctl stop
scripts/streamerctl run         # foreground, debug — KHÔNG qua systemd
```

Cấu hình (URL camera, username, **mật khẩu**) nằm trong `~/.config/bean-streamer/env` (quyền `0600`, tạo lúc `install`); danh sách nhiều camera nằm trong `~/.config/bean-streamer/cameras.toml` (template chỉ chú thích được sinh sẵn lúc `install`). Điền giá trị thật rồi `streamerctl restart`. Secret không nằm trong script hay unit file; journal không in giá trị.

Bật chạy cùng phiên đăng nhập (user service tắt khi logout nếu không linger):

```sh
loginctl enable-linger
```

Unit hardening: `NoNewPrivileges`, `RestrictRealtime`, `LockPersonality`, `RestrictSUIDSGID`, `UMask=0077` — cùng tập đã chứng minh chạy được với `bean.service`. **Không** dùng PrivateTmp/ProtectSystem=strict/ProtectHome/RestrictNamespaces/ProtectKernel*: systemd --user trên máy này bị cấm setup namespace + capabilities lúc spawn — unit chết `218/CAPABILITIES` và restart vô hạn. Relay không ghi file nào (log vào journald) nên không cần thêm.

### Cho agent bean (it-security, security-scan) kiểm soát

Để agent với role `it-security`/`security-scan` điều khiển streamer qua tool `run_shell` (host mode), thêm `streamerctl` vào whitelist trong `bean.toml`:

```toml
[security.sandbox]
mode = "host"
host_allow_programs = ["streamerctl"]
```

Khi đó `run_shell` lệnh `streamerctl status` / `logs` chạy `Safe` (Q8). **Trade-off cần biết:** whitelist khớp **chữ đầu** của lệnh nên `streamerctl stop`/`restart` cũng được phép — agent có thể làm rớt camera. Cân nhắc: chỉ cho `it-security` (bảo mật) còn `security-scan` giữ default `Dangerous` (hỏi mỗi lần), hoặc dùng `systemctl --user` trực tiếp (không whitelist ⇒ Dangerous, luôn hỏi). RBAC của bean quyết định role nào được gì; xem `bean.example.toml` mục `[[roles]]`.

## Debug: kẹt ở "connecting"

Log mặc định `RUST_LOG=info` (env_logger) đã bật sẵn. Log của `webrtc_ice`/`webrtc_mdns` lộ toàn bộ
mạch ICE: mDNS discovery, candidate pair, prflx, lý do rớt. Muốn soi sâu hơn:

```sh
RUST_LOG=info,webrtc_ice=debug,webrtc_mdns=debug cargo run -- --rtsp-url ...
```

Hiện tượng đáng nhớ:

- **"pingAllCandidates called with no candidate pairs"** lặp mãi — server chưa có remote candidate nào
  (candidate `.local` của Chrome chưa resolve xong); bình thường sẽ hết trong vài trăm ms khi browser
  gửi connectivity check tới (prflx). Nếu kéo dài ⇒ browser không tới được server.
- **Slot bị giữ mãi, retry nhận 409** — đây là lý do có watchdog 45s: một pc chưa từng có pair thì
  ICE agent không bao giờ tự chuyển `Failed`, pc sẽ sống vô hạn. Watchdog đóng pc và log
  `peer never connected within 45s (last ICE state …)`.
- Trạng thái trang web hiện **`ICE: … · kết nối: …`** riêng biệt; `iceConnectionState` mới là tín hiệu
  thật (`connectionState` của Chrome treo ở `connecting` lâu hơn nhiều).

Probe E2E không cần camera thật (dùng cho điều tra, không thuộc binary):

```sh
python3 tests/fixtures/fake_rtsp.py &          # RTSP giả: OPTIONS/DESCRIBE/SETUP/PLAY, không media
cargo run -- --port 8766 --rtsp-url rtsp://127.0.0.1:8554/live &
node tests/fixtures/chrome_probe.mjs http://127.0.0.1:8766/   # headless Chrome thật qua CDP
node tests/fixtures/chrome_probe.mjs http://127.0.0.1:8766/ 2500   # SIGKILL chrome giữa chừng để test recovery
```

Đã xác minh bằng probe này (2026-12-11, Chrome thật trên cùng máy, binary release
có `--password-env`): kết nối `connected` trong <1s ngay lần đầu, zombie sau SIGKILL
được dọn trong ~30s, retry sau đó thành công. Server **tắt mDNS** nên candidate
`.local` của Chrome bị bỏ qua (log: `remote mDNS candidate added, but mDNS is
disabled`) — connection đi qua **prflx**: connectivity check của browser tới
server và server phải trả lời được. Test loopback `tests/ice_loopback.rs` phủ cả
ba đường: candidate IP thật, offer `.local` (nối qua prflx), và prflx-only.

## Bí mật và an toàn

- Không đặt thông tin đăng nhập trong URL, CLI, log, HTML hay file; parser từ chối URL có userinfo.
- Password chỉ tồn tại trong bộ nhớ tiến trình (struct `Credentials` có `Debug` thủ công che mật khẩu).
- Guardrail SSRF: host camera phải phân giải về private/loopback (checked cả ở startup lẫn lúc connect).
- Chỉ dùng camera bạn được phép truy cập; pipeline read-only — không PTZ, không ghi/cấu hình camera.
- Whitespace: server không xác thực browser; mạng LAN tin cậy hoặc loopback thôi.

## Kiểm thử và xác minh

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` — **đã chạy, 62/62 test pass** (52 unit — gồm 12 test audio, 8 test cameras.toml — + 6 test main (offer/cameras/fallback) + 3 loopback ICE + 1 đọc offer thật của Chrome).
- Test phủ: parse URL/guardrail IP, RTP header (padding/extension/CSRC), phân loại NAL/FU-A, ráp FU-A + ranh giới frame + chèn SPS/PPS + seq gap, Digest auth khớp ví dụ RFC 2617, Basic base64, parse challenge quote/unquote, parse SDP (control `*`/relative/absolute, chọn PT H264), parse response head; audio — parse SDP audio + thứ tự ưu tiên codec + fmtp AAC, AU RFC 3640 (kể cả payload lỗi), anchor a-law + ranh giới segment, resampler (hằng số đúng qua chunk, đúng tỉ lệ 44.1k→8k).
- **Loopback WebRTC** (`tests/ice_loopback.rs`): webrtc-rs peer nối được `handle_offer` qua 3 đường — candidate IP thật, mDNS `.local` (QueryAndGather), và **prflx-only** (offer bị strip hết candidate). Fixa `tests/fixtures/chrome_offer.sdp` là offer thật do headless Chrome sinh ra; `tests/chrome_offer.rs` khẳng định answer không reject m-line, không lộ `.local`, còn H264.
- E2E với Chrome thật qua probe (mục Debug ở trên): connected + zombie recovery đã xác minh.
- **Đã xác minh với camera thật** (2026-12-11): probe Chrome headless nối `rtsp://192.168.1.16:554/live` (Digest auth bằng mật khẩu trong env file, 0600) — `ice:connected · conn:connected` ngay lần đầu. Luồng RTP thật + auth thật + browser decode video đều OK.
