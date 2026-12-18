import { describe, expect, it, vi } from "vitest";

import { ApiRequestError } from "@/api/client";
import {
  cameraErrorFromApi,
  type IceGatheringSource,
  statusFromPeerState,
  waitIceGathering,
} from "./protocol";

describe("cameraErrorFromApi", () => {
  it("map 409/404/501/502/400/422 đúng mã nghiệp vụ", () => {
    expect(cameraErrorFromApi(new ApiRequestError(409, "relay_rejected", "x"))).toBe("busy");
    expect(cameraErrorFromApi(new ApiRequestError(404, "camera_not_found", "x"))).toBe("cameraNotFound");
    expect(cameraErrorFromApi(new ApiRequestError(501, "relay_rejected", "x"))).toBe("notConfigured");
    expect(cameraErrorFromApi(new ApiRequestError(502, "relay_unreachable", "x"))).toBe("relayDown");
    expect(cameraErrorFromApi(new ApiRequestError(400, "invalid_offer", "x"))).toBe("invalidOffer");
    expect(cameraErrorFromApi(new ApiRequestError(422, "http_error", "x"))).toBe("invalidOffer");
  });

  it("lỗi khác ApiRequestError hoặc mã lạ là generic", () => {
    expect(cameraErrorFromApi(new Error("RTCPeerConnection died"))).toBe("generic");
    expect(cameraErrorFromApi(undefined)).toBe("generic");
    expect(cameraErrorFromApi(new ApiRequestError(401, "unauthorized", "x"))).toBe("generic");
  });
});

describe("statusFromPeerState", () => {
  it("connected → connected, failed/disconnected → error", () => {
    expect(statusFromPeerState("connected")).toBe("connected");
    expect(statusFromPeerState("failed")).toBe("error");
    expect(statusFromPeerState("disconnected")).toBe("error");
  });

  it("new/closed không đổi UI (hook tự quản khi đóng phiên)", () => {
    expect(statusFromPeerState("new")).toBeNull();
    expect(statusFromPeerState("closed")).toBeNull();
  });
});

describe("waitIceGathering", () => {
  function fakePeer(initial: RTCIceGatheringState): IceGatheringSource & {
    set(state: RTCIceGatheringState): void;
    listenerCount(): number;
    /** Bắn sự kiện `icegatheringstatechange` thủ công. */
    notify(): void;
  } {
    let state = initial;
    let listener: (() => void) | null = null;
    return {
      get iceGatheringState() {
        return state;
      },
      set(next: RTCIceGatheringState) {
        state = next;
      },
      addEventListener(_type: "icegatheringstatechange", listener_: () => void) {
        listener = listener_;
      },
      removeEventListener() {
        listener = null;
      },
      listenerCount() {
        return listener === null ? 0 : 1;
      },
      notify() {
        listener?.();
      },
    };
  }

  it("đã complete thì resolve ngay, không gắn listener", async () => {
    const peer = fakePeer("complete");
    await expect(waitIceGathering(peer, 50)).resolves.toBeUndefined();
    expect(peer.listenerCount()).toBe(0);
  });

  it("gathering xong giữa chừng thì resolve sớm và gỡ listener", async () => {
    vi.useFakeTimers();
    try {
      const peer = fakePeer("gathering");
      const pending = waitIceGathering(peer, 5_000);
      expect(peer.listenerCount()).toBe(1);
      peer.set("complete");
      peer.notify();
      await vi.advanceTimersByTimeAsync(0);
      await expect(pending).resolves.toBeUndefined();
      expect(peer.listenerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("hết timeout vẫn resolve và gỡ listener — không treo phiên", async () => {
    vi.useFakeTimers();
    try {
      const peer = fakePeer("gathering");
      const pending = waitIceGathering(peer, 3_000);
      await vi.advanceTimersByTimeAsync(3_000);
      await expect(pending).resolves.toBeUndefined();
      expect(peer.listenerCount()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });
});
