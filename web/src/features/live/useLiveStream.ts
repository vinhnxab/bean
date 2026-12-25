import { type RefObject, useCallback, useEffect, useRef, useState } from "react";

import { ApiRequestError, api } from "@/api/client";
import {
  type LiveErrorCode,
  type LiveStatus,
  liveErrorFromApi,
  statusFromPeerState,
  waitIceGathering,
} from "./protocol";

/** Trần đợi ICE gathering — khớp trang gốc của relay (3s). */
const ICE_GATHERING_TIMEOUT_MS = 3_000;

/**
 * Vòng đời một phiên livestream trong trang Livestream.
 *
 * # Giao thức (M36)
 *
 * 1. Người dùng chủ động chọn webcam hoặc chia sẻ màn hình; không xin quyền trước.
 * 2. Track video được gửi sendonly qua WebRTC tới bean-streamer.
 * 3. `createOffer` + đợi gathering xong (hoặc 3s), sau đó signaling đi qua Bean.
 * 4. Người dùng dừng hoặc rời trang thì đóng peer và dừng các track local.
 *
 * # Dọn dẹp
 *
 * Peer cũ phải `close()` trước khi tạo phiên mới (bean-streamer chỉ có **một**
 * peer tại một thời điểm). Unmount cũng đóng peer: rời trang là nhả slot ngay.
 */
export type LiveSource = "camera" | "screen";

export function useLiveStream(videoRef: RefObject<HTMLVideoElement | null>) {
  const [status, setStatus] = useState<LiveStatus>("idle");
  const [errorCode, setErrorCode] = useState<LiveErrorCode | null>(null);
  const [detail, setDetail] = useState<string | null>(null);
  const peerRef = useRef<RTCPeerConnection | null>(null);
  const streamRef = useRef<MediaStream | null>(null);

  /** Đóng peer hiện tại (nếu còn) và nhả `<video>`. Không đổi status — caller quyết định. */
  const closePeer = useCallback(() => {
    const peer = peerRef.current;
    if (peer) {
      peerRef.current = null;
      peer.onconnectionstatechange = null;
      peer.ontrack = null;
      peer.close();
    }
    const stream = streamRef.current;
    streamRef.current = null;
    stream?.getTracks().forEach((track) => {
      track.stop();
    });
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
    async (source: LiveSource) => {
      closePeer();
      setStatus("connecting");
      setErrorCode(null);
      setDetail(null);

      const peer = new RTCPeerConnection({ iceServers: [] });
      peerRef.current = peer;
      let stream: MediaStream;
      try {
        stream =
          source === "screen"
            ? await navigator.mediaDevices.getDisplayMedia({
                video: { frameRate: { ideal: 30, max: 30 } },
                audio: false,
              })
            : await navigator.mediaDevices.getUserMedia({ video: true, audio: false });
        // "motion" bảo encoder ưu tiên frame rate thay vì chi tiết nét từng chữ —
        // mặc định Chrome encode màn hình tĩnh gần như ngừng gửi frame (0–1 fps)
        // khiến YouTube tính là thiếu dữ liệu.
        stream.getVideoTracks().forEach((track) => {
          track.contentHint = "motion";
        });
        // Micro (M36.2): track audio xin riêng — getUserMedia ở trên cố ý
        // audio:false. Không có micro hoặc bị từ chối thì phiên vẫn chạy,
        // chỉ video-only (ffmpeg bồi silence).
        try {
          const mic = await navigator.mediaDevices.getUserMedia({
            audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true },
          });
          for (const audioTrack of mic.getAudioTracks()) {
            stream.addTrack(audioTrack);
          }
        } catch {
          // Không micro — tiếp tục video-only.
        }
      } catch (error) {
        if (peerRef.current === peer) {
          closePeer();
          setErrorCode("captureDenied");
          setDetail(error instanceof Error ? error.message : null);
          setStatus("error");
        }
        return;
      }
      if (peerRef.current !== peer) {
        stream.getTracks().forEach((track) => {
          track.stop();
        });
        return;
      }
      streamRef.current = stream;
      const videoTrack = stream.getVideoTracks()[0];
      if (!videoTrack) {
        closePeer();
        setErrorCode("captureUnavailable");
        setStatus("error");
        return;
      }
      const preview = videoRef.current;
      if (preview) preview.srcObject = stream;
      videoTrack.onended = stop;
      peer.addTrack(videoTrack, stream);
      // Track audio phải được add trước createOffer để SDP mang m-line Opus —
      // bean-streamer dựa vào đó nhận track audio (RTP UDP loopback cho ffmpeg).
      for (const audioTrack of stream.getAudioTracks()) {
        peer.addTrack(audioTrack, stream);
      }
      const transceiver = peer.getTransceivers().find((item) => item.sender.track === videoTrack);
      const capabilities = RTCRtpSender.getCapabilities("video");
      const h264 =
        capabilities?.codecs.filter((codec) => codec.mimeType.toLowerCase() === "video/h264") ?? [];
      if (transceiver && h264.length > 0) transceiver.setCodecPreferences(h264);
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
        if (h264.length === 0) {
          throw new ApiRequestError(
            415,
            "live_h264_unavailable",
            "Trình duyệt không hỗ trợ mã hoá H.264 để phát trực tiếp.",
          );
        }
        await peer.setLocalDescription(await peer.createOffer());
        await waitIceGathering(peer, ICE_GATHERING_TIMEOUT_MS);
        const offer = peer.localDescription;
        if (peerRef.current !== peer || offer === null) return;
        const answer = await api.liveOffer({ type: offer.type, sdp: offer.sdp });
        if (peerRef.current !== peer) return;
        if (answer.type !== "answer") {
          throw new ApiRequestError(502, "live_invalid_response", "bean-streamer trả answer sai loại SDP");
        }
        await peer.setRemoteDescription({ type: answer.type, sdp: answer.sdp });
        // Ép encoder của Chrome cho phép băng thông tới 2500 Kbps sau khi negotiate
        // xong — mặc định screen share của Chrome chỉ dùng ~200 Kbps (màn tĩnh),
        // thấp hơn nhiều so với 2500 Kbps YouTube khuyến nghị.
        const sender = peer.getSenders().find((item) => item.track === videoTrack);
        if (sender) {
          try {
            const params = sender.getParameters();
            if (params.encodings.length === 0) params.encodings = [{}];
            params.encodings[0].maxBitrate = 2_500_000;
            // "maintain-resolution": mặc định Chrome ưu tiên fps và co độ phân
            // giải xuống 240px khi bitrate thấp. Giữ nguyên kích thước màn hình.
            params.degradationPreference = "maintain-resolution";
            await sender.setParameters(params);
          } catch {
            // Trình duyệt không nhận setParameters — vẫn stream được, chỉ thấp hơn.
          }
        }
        // Giữ "connecting" tới khi `connectionState === connected` — sự kiện
        // onconnectionstatechange sẽ chuyển status, đừng hứa trước qua sớm.
      } catch (error) {
        if (peerRef.current !== peer) return;
        closePeer();
        setErrorCode(liveErrorFromApi(error));
        setDetail(error instanceof ApiRequestError ? error.message : null);
        setStatus("error");
      }
    },
    [closePeer, videoRef, stop],
  );

  // Rời trang = đóng peer ngay để nhả slot duy nhất của bean-streamer.
  useEffect(() => closePeer, [closePeer]);

  return { status, errorCode, detail, start, stop };
}
