/**
 * Media: WebRTC camera streaming, RTMP live streaming, Web Push notifications.
 */

import type {
  LiveAnswerResponse,
  LiveOfferRequest,
  LiveRtmpSettingsResponse,
  LiveRtmpUrlPutRequest,
  LiveRtmpUrlPutResponse,
  PushKeyResponse,
  PushStatusResponse,
  PushSubscribeRequest,
  PushTestResponse,
  PushUnsubscribeRequest,
  StreamerAnswerResponse,
  StreamerCamerasResponse,
  StreamerOfferRequest,
} from "@/api/bindings";
import { requestJson } from "@/api/core";

export const mediaApi = {
  // --- Web Push (VAPIZ) ------------------------------------------------

  /**
   * Trạng thái Web Push + danh sách thiết bị đã đăng ký (chỉ admin). Lỗi khóa
   * VAPID không chết endpoint: `configured = false` để UI tắt nút đăng ký.
   */
  pushStatus: (signal?: AbortSignal) => requestJson<PushStatusResponse>("/api/push", { signal }),

  /** Public key VAPID (base64url) cho `pushManager.subscribe` — giá trị công khai, không phải secret. */
  pushKey: (signal?: AbortSignal) => requestJson<PushKeyResponse>("/api/push/key", { signal }),

  /** Đăng ký thiết bị nhận push (chỉ admin); trả 204 khi xong. */
  pushSubscribe: (request: PushSubscribeRequest) =>
    requestJson<void>("/api/push/subscribe", { method: "POST", body: request }),

  /** Gỡ subscription theo endpoint (chỉ admin); 404 khi server chưa có — coi như đã gỡ xong. */
  pushUnsubscribe: (request: PushUnsubscribeRequest) =>
    requestJson<void>("/api/push/unsubscribe", { method: "POST", body: request }),

  /** Gửi thông báo thử tới mọi thiết bị — xác nhận ngay điện thoại có nhận không. */
  pushTest: () => requestJson<PushTestResponse>("/api/push/test", { method: "POST", body: {} }),

  // --- Camera (proxy signaling Bean Streamer, D33.8) ---------------------

  /**
   * Danh sách camera đã cấu hình trong `cameras.toml` của bean-streamer (D33.10):
   * `id`, tên hiển thị và cờ đang có người xem. Danh sách rỗng nghĩa là relay
   * chạy legacy `--rtsp-url` (một camera ẩn danh) hoặc chưa chạy.
   */
  streamerCameras: (signal?: AbortSignal) =>
    requestJson<StreamerCamerasResponse>("/api/streamer/cameras", { signal }),

  /**
   * Trao đổi SDP: gửi offer của trình duyệt, nhận answer của relay. Bean giữ
   * nguyên mã HTTP của relay — 409 đã có người xem, 501 chưa cấu hình camera,
   * 502 relay không chạy. Khi relay chưa chạy, Bean tự khởi động qua
   * `streamerctl start` rồi forward lại — request này có thể chậm hơn bình
   * thường vài giây lần đầu (401/400 do Bean tự kiểm trước khi forward).
   */
  streamerOffer: (request: StreamerOfferRequest) =>
    requestJson<StreamerAnswerResponse>("/api/streamer/offer", {
      method: "POST",
      body: request,
    }),

  /**
   * Trao đổi SDP livestream: gửi offer của trình duyệt, nhận answer của bean-streamer.
   * Bean giữ nguyên mã HTTP của bean-streamer — 400 offer không hợp lệ, 501 chưa
   * cấu hình RTMPS, 502 bean-streamer không chạy.
   */
  liveOffer: (request: LiveOfferRequest) =>
    requestJson<LiveAnswerResponse>("/api/live/offer", {
      method: "POST",
      body: request,
    }),

  /**
   * Cờ cấu hình RTMPS của bean-streamer (M36.1) — chỉ `configured`, **không**
   * có giá trị URL (chứa stream key, D34.8).
   */
  liveRtmpSettings: (signal?: AbortSignal) =>
    requestJson<LiveRtmpSettingsResponse>("/api/live/settings", { signal }),

  /**
   * Lưu URL RTMPS (kèm stream key) vào env của bean-streamer rồi restart dịch
   * vụ (M36.1). Admin + step-up mật khẩu (D19.5); giá trị chỉ đi qua request
   * đúng một lần, không log. Lỗi: 401 `invalid_password`, 429 `rate_limited`,
   * 422 `invalid_url`, 403 `admin_required`.
   */
  putLiveRtmpUrl: (request: LiveRtmpUrlPutRequest) =>
    requestJson<LiveRtmpUrlPutResponse>("/api/live/rtmp-url", {
      method: "PUT",
      body: request,
    }),
};
