import { describe, expect, it, vi } from "vitest";

import { ApiRequestError } from "@/api/client";
import {
  type IceGatheringSource,
  liveErrorFromApi,
  rtmpUrlIssue,
  statusFromPeerState,
  waitIceGathering,
} from "./protocol";

describe("liveErrorFromApi", () => {
  it("map 409/501/502/400/422/415 đúng mã nghiệp vụ", () => {
    expect(liveErrorFromApi(new ApiRequestError(409, "live_busy", "x"))).toBe("busy");
    expect(liveErrorFromApi(new ApiRequestError(501, "live_not_configured", "x"))).toBe("notConfigured");
    expect(liveErrorFromApi(new ApiRequestError(502, "live_unreachable", "x"))).toBe("streamerDown");
    expect(liveErrorFromApi(new ApiRequestError(400, "invalid_offer", "x"))).toBe("invalidOffer");
    expect(liveErrorFromApi(new ApiRequestError(422, "http_error", "x"))).toBe("invalidOffer");
    expect(liveErrorFromApi(new ApiRequestError(415, "live_h264_unavailable", "x"))).toBe("h264Unavailable");
  });

  it("lỗi khác ApiRequestError hoặc mã lạ là generic", () => {
    expect(liveErrorFromApi(new Error("RTCPeerConnection died"))).toBe("generic");
    expect(liveErrorFromApi(undefined)).toBe("generic");
    expect(liveErrorFromApi(new ApiRequestError(401, "unauthorized", "x"))).toBe("generic");
  });
});

describe("rtmpUrlIssue", () => {
  it("URL hợp lệ rtmp:// và rtmps:// trả null", () => {
    expect(rtmpUrlIssue("rtmps://push.tiktokcdn.com/live/1234?key=abc")).toBeNull();
    expect(rtmpUrlIssue("rtmp://example.com/live/key")).toBeNull();
  });

  it("rỗng hoặc toàn khoảng trắng là rtmpEmpty", () => {
    expect(rtmpUrlIssue("")).toBe("live.rtmpEmpty");
    expect(rtmpUrlIssue("   ")).toBe("live.rtmpEmpty");
  });

  it("prefix sai là rtmpBadPrefix (chặn trước khi step-up)", () => {
    expect(rtmpUrlIssue("https://example.com/live")).toBe("live.rtmpBadPrefix");
    expect(rtmpUrlIssue("RTMP://example.com/live")).toBe("live.rtmpBadPrefix");
    expect(rtmpUrlIssue("rtmps:/example.com/live")).toBe("live.rtmpBadPrefix");
  });
});

describe("statusFromPeerState", () => {
  it("connected → streaming, failed/disconnected → error", () => {
    expect(statusFromPeerState("connected")).toBe("streaming");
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
      notify() {
        listener?.();
      },
    };
  }

  it("resolve ngay khi đã complete", async () => {
    await expect(waitIceGathering(fakePeer("complete"), 10)).resolves.toBeUndefined();
  });

  it("resolve khi gathering hoàn tất trước timeout", async () => {
    vi.useFakeTimers();
    const peer = fakePeer("gathering");
    const pending = waitIceGathering(peer, 1_000);
    peer.set("complete");
    peer.notify();
    await expect(pending).resolves.toBeUndefined();
    vi.useRealTimers();
  });

  it("hết timeout vẫn resolve (bean-streamer nhận offer không cần trickle đầy đủ)", async () => {
    vi.useFakeTimers();
    const pending = waitIceGathering(fakePeer("gathering"), 50);
    vi.advanceTimersByTime(51);
    await expect(pending).resolves.toBeUndefined();
    vi.useRealTimers();
  });
});
