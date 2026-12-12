import { ApiRequestError } from "@/api/client";

/**
 * Logic thuần của trang Livestream — tách khỏi React để test được mà không cần
 * WebRTC thật (agents.md mục 0.10: frontend tách logic khỏi component và I/O).
 *
 * Giao thức khớp `crates/bean-streamer/src/main.rs` (`POST /api/live/offer`):
 * offer gửi video, đợi ICE gathering (tối đa 3s) rồi POST qua proxy
 * `/api/live/offer` (M36). Bean giữ nguyên mã HTTP của bean-streamer — 400 offer
 * không hợp lệ, 501 chưa cấu hình RTMPS, 502 bean-streamer không chạy.
 */

/** Lỗi livestream, map theo mã HTTP ổn định của proxy/bean-streamer. */
export type LiveErrorCode =
  | "notConfigured"
  | "streamerDown"
  | "invalidOffer"
  | "busy"
  | "connectionLost"
  | "captureDenied"
  | "captureUnavailable"
  | "h264Unavailable"
  | "generic";

/** Status của phiên livestream — `error` đi kèm `LiveErrorCode` trong hook. */
export type LiveStatus = "idle" | "connecting" | "streaming" | "error";

/** Lỗi → mã hiển thị: 409 slot stream đang bận, 501 lỗi nghiệp vụ, 502 bean-streamer không chạy. */
export function liveErrorFromApi(error: unknown): LiveErrorCode {
  if (!(error instanceof ApiRequestError)) return "generic";
  switch (error.status) {
    case 409:
      return "busy";
    case 501:
      return "notConfigured";
    case 502:
      return "streamerDown";
    case 400:
    case 422:
      return "invalidOffer";
    case 415:
      return "h264Unavailable";
    default:
      return "generic";
  }
}

/**
 * `RTCPeerConnectionState` → trạng thái hiển thị; `null` là trạng thái không cần
 * đổi UI (`new`/`closed` — hook tự quản khi đóng peer).
 */
export function statusFromPeerState(state: RTCPeerConnectionState): LiveStatus | null {
  switch (state) {
    case "connected":
      return "streaming";
    case "failed":
    case "disconnected":
      // `disconnected` có thể tự hồi phục, nhưng với bean-streamer một-peer thì
      // gần như là mất phiên — báo lỗi để người dùng bấm thử lại.
      return "error";
    default:
      return null;
  }
}

/** Phần `RTCPeerConnection` mà {@link waitIceGathering} cần — test dựng giả. */
export type IceGatheringSource = {
  readonly iceGatheringState: RTCIceGatheringState;
  addEventListener(type: "icegatheringstatechange", listener: () => void): void;
  removeEventListener(type: "icegatheringstatechange", listener: () => void): void;
};

/**
 * Đợi ICE gathering xong (hoặc hết `timeoutMs`) trước khi gửi offer — bean-streamer
 * cần candidate trong SDP để trả answer nối được ngay, một trao đổi thôi.
 */
export function waitIceGathering(peer: IceGatheringSource, timeoutMs: number): Promise<void> {
  if (peer.iceGatheringState === "complete") return Promise.resolve();
  return new Promise((resolve) => {
    const done = () => {
      window.clearTimeout(timer);
      peer.removeEventListener("icegatheringstatechange", onStateChange);
      resolve();
    };
    const onStateChange = () => {
      if (peer.iceGatheringState === "complete") done();
    };
    const timer = window.setTimeout(done, timeoutMs);
    peer.addEventListener("icegatheringstatechange", onStateChange);
  });
}

/**
 * Kiểm tra URL RTMPS người dùng dán vào khung Cấu hình trên trang `/live`
 * (M36.1) trước khi gọi PUT — chặn sớm những lỗi server chắc chắn từ chối để
 * không tốn một step-up mật khẩu vô ích. Trả `null` khi hợp lệ.
 */
export function rtmpUrlIssue(url: string): "live.rtmpEmpty" | "live.rtmpBadPrefix" | null {
  const trimmed = url.trim();
  if (trimmed === "") return "live.rtmpEmpty";
  if (!trimmed.startsWith("rtmp://") && !trimmed.startsWith("rtmps://")) return "live.rtmpBadPrefix";
  return null;
}

/** Từ điển lỗi → khoá i18n (typed để thêm khoá mới là compiler bắt thiếu bản dịch). */
export const LIVE_ERROR_KEY = {
  notConfigured: "live.errorNotConfigured",
  streamerDown: "live.errorStreamerDown",
  invalidOffer: "live.errorInvalidOffer",
  busy: "live.errorBusy",
  connectionLost: "live.errorConnectionLost",
  captureDenied: "live.errorCaptureDenied",
  captureUnavailable: "live.errorCaptureUnavailable",
  h264Unavailable: "live.errorH264Unavailable",
  generic: "live.errorGeneric",
} as const satisfies Record<LiveErrorCode, string>;
