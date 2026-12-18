import { ApiRequestError } from "@/api/client";
import type { MessageKey } from "@/i18n/vi";

/**
 * Logic thuần của trang Camera — tách khỏi React để test được mà không cần
 * WebRTC thật (agents.md mục 0.10: frontend tách logic khỏi component và I/O).
 *
 * Giao thức khớp `crates/bean-streamer/web/index.html`: offer nhận-only video,
 * đợi ICE gathering (tối đa 3s) rồi POST qua proxy `/api/streamer/offer` (D33.8).
 */

/** Lỗi xem camera, map theo mã HTTP ổn định của proxy/relay. */
export type CameraErrorCode =
  | "busy"
  | "notConfigured"
  | "cameraNotFound"
  | "relayDown"
  | "invalidOffer"
  | "connectionLost"
  | "generic";

/** Status của phiên xem — `error` đi kèm `CameraErrorCode` trong hook. */
export type CameraStatus = "idle" | "connecting" | "connected" | "error";

/** Lỗi → mã hiển thị: 409/501 là lỗi nghiệp vụ của relay, 502 relay không chạy. */
export function cameraErrorFromApi(error: unknown): CameraErrorCode {
  if (!(error instanceof ApiRequestError)) return "generic";
  switch (error.status) {
    case 409:
      return "busy";
    case 501:
      return "notConfigured";
    case 404:
      // Đa camera (D33.10): id trong offer không khớp cameras.toml — UI mặc định
      // hiển thị lại danh sách nên hiếm khi gặp, phòng khi danh sách đã lỗi thời.
      return "cameraNotFound";
    case 502:
      return "relayDown";
    case 400:
    case 422:
      return "invalidOffer";
    default:
      return "generic";
  }
}

/**
 * `RTCPeerConnectionState` → trạng thái hiển thị; `null` là trạng thái không cần
 * đổi UI (`new`/`closed` — hook tự quản khi đóng peer).
 */
export function statusFromPeerState(state: RTCPeerConnectionState): CameraStatus | null {
  switch (state) {
    case "connected":
      return "connected";
    case "failed":
    case "disconnected":
      // `disconnected` có thể tự hồi phục, nhưng với relay một-peer thì gần như
      // là mất phiên — báo lỗi để người dùng bấm thử lại (relay tự dọn sau ~45s).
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
 * Đợi ICE gathering xong (hoặc hết `timeoutMs`) trước khi gửi offer — relay cần
 * candidate trong SDP để trả answer nối được ngay, một trao đổi thôi.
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

/** Từ điển lỗi → khoá i18n (typed để thêm khoá mới là compiler bắt thiếu bản dịch). */
export const CAMERA_ERROR_KEY: Record<CameraErrorCode, MessageKey> = {
  busy: "camera.errorBusy",
  notConfigured: "camera.errorNotConfigured",
  cameraNotFound: "camera.errorCameraNotFound",
  relayDown: "camera.errorRelayDown",
  invalidOffer: "camera.errorInvalidOffer",
  connectionLost: "camera.errorConnectionLost",
  generic: "camera.errorGeneric",
};
