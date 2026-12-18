import { type RefObject, useCallback, useEffect, useRef, useState } from "react";

import { ApiRequestError, api } from "@/api/client";
import {
  type CameraErrorCode,
  type CameraStatus,
  cameraErrorFromApi,
  statusFromPeerState,
  waitIceGathering,
} from "./protocol";

/** Trần đợi ICE gathering — khớp trang gốc của relay (3s). */
const ICE_GATHERING_TIMEOUT_MS = 3_000;

/**
 * Vòng đời một phiên xem camera trong trang Camera.
 *
 * # Giao thức (D33.8)
 *
 * 1. `RTCPeerConnection` không ICE server (mọi thứ trong LAN).
 * 2. Thêm transceiver video + audio `recvonly` — trình duyệt chỉ nhận, không gửi
 *    (camera không có audio thì track audio im lặng, SDP vẫn hợp lệ — D33.9).
 * 3. `createOffer` + đợi gathering xong (hoặc 3s) rồi POST qua proxy của Bean;
 *    relay trả answer kèm candidate `192.168.x` của nó.
 * 4. `setRemoteDescription(answer)` → media nối P2P, signaling không chạm lại.
 *
 * # Đa camera (D33.10)
 *
 * `start(cameraId)` gắn id camera vào offer; mỗi camera có **một** slot riêng
 * nên hai người xem hai camera khác nhau chạy song song, còn hai người xem cùng
 * một camera thì người sau nhận 409. Bỏ `cameraId` = camera mặc định (camera
 * đầu trong `cameras.toml`, hoặc luồng legacy `--rtsp-url`).
 *
 * # Dọn dẹp
 *
 * Peer cũ phải `close()` trước khi tạo phiên mới (mỗi camera chỉ có **một**
 * slot — peer zombie giữ slot tới khi watchdog của relay dọn sau ~45s).
 * Unmount cũng đóng peer: rời trang là nhả slot ngay, không đợi watchdog.
 */
export function useCameraStream(videoRef: RefObject<HTMLVideoElement | null>) {
  const [status, setStatus] = useState<CameraStatus>("idle");
  const [errorCode, setErrorCode] = useState<CameraErrorCode | null>(null);
  const [detail, setDetail] = useState<string | null>(null);
  const peerRef = useRef<RTCPeerConnection | null>(null);

  /** Đóng peer hiện tại (nếu còn) và nhả `<video>`. Không đổi status — caller quyết định. */
  const closePeer = useCallback(() => {
    const peer = peerRef.current;
    if (peer) {
      // Gắn cờ phiên đã đóng TRƯỚC khi close: sự kiện state cũ bắn muộn phải thấy
      // `peerRef.current !== peer` rồi mới im, không đè status của phiên mới.
      peerRef.current = null;
      peer.onconnectionstatechange = null;
      peer.ontrack = null;
      peer.close();
    }
    const video = videoRef.current;
    if (video) video.srcObject = null;
  }, [videoRef]);

  const stop = useCallback(() => {
    closePeer();
    setStatus("idle");
    setErrorCode(null);
    setDetail(null);
  }, [closePeer]);

  const start = useCallback(
    async (cameraId?: string) => {
      closePeer();
      setStatus("connecting");
      setErrorCode(null);
      setDetail(null);

      const peer = new RTCPeerConnection({ iceServers: [] });
      peerRef.current = peer;
      peer.addTransceiver("video", { direction: "recvonly" });
      peer.addTransceiver("audio", { direction: "recvonly" });
      peer.ontrack = (event) => {
        const video = videoRef.current;
        if (video) video.srcObject = event.streams[0] ?? null;
      };
      // Đổi state của peer phải bỏ qua phiên đã đóng: sự kiện cũ bắn muộn không
      // được đè status của phiên mới.
      // `connectionState` tổng hợp cả ICE lẫn DTLS — chỉ cần theo dõi một nguồn;
      // theo dõi thêm `iceConnectionState` là hai nguồn cùng báo một sự kiện.
      peer.onconnectionstatechange = () => {
        if (peerRef.current !== peer) return;
        const next = statusFromPeerState(peer.connectionState);
        if (next === null) return;
        if (next === "error") {
          setErrorCode("connectionLost");
          setDetail(null);
        }
        setStatus(next);
      };

      try {
        await peer.setLocalDescription(await peer.createOffer());
        await waitIceGathering(peer, ICE_GATHERING_TIMEOUT_MS);
        const offer = peer.localDescription;
        if (peerRef.current !== peer || offer === null) return;
        const answer = await api.streamerOffer({
          type: offer.type,
          sdp: offer.sdp,
          ...(cameraId !== undefined && cameraId !== "" ? { camera: cameraId } : {}),
        });
        if (peerRef.current !== peer) return;
        if (answer.type !== "answer") {
          throw new ApiRequestError(502, "relay_invalid_response", "relay trả answer sai loại SDP");
        }
        await peer.setRemoteDescription({ type: answer.type, sdp: answer.sdp });
        // Giữ "connecting" tới khi `connectionState === connected` — sự kiện
        // onconnectionstatechange sẽ chuyển status, đừng hứa trước qua sớm.
      } catch (error) {
        if (peerRef.current !== peer) return;
        closePeer();
        setErrorCode(cameraErrorFromApi(error));
        setDetail(error instanceof ApiRequestError ? error.message : null);
        setStatus("error");
      }
    },
    [closePeer, videoRef],
  );

  // Rời trang = đóng peer ngay để nhả slot duy nhất của relay cho người xem sau.
  useEffect(() => closePeer, [closePeer]);

  return { status, errorCode, detail, start, stop };
}
