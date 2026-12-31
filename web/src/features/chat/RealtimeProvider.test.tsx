import { useQuery } from "@tanstack/react-query";
import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { HttpResponse, http } from "msw";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ServerMsg } from "@/api/bindings";
import { api } from "@/api/client";
import { queryKeys } from "@/features/auth/queries";
import { setFreehandEnabled } from "@/features/chat/freehand";
import { RealtimeProvider, useRealtime } from "@/features/chat/RealtimeProvider";
import { resetAudioContextForTests } from "@/lib/attention";
import { NOTIFY_STORAGE_KEY } from "@/lib/notify";
import { useChatStore } from "@/store/chat";
import { installFakeAttention } from "@/test/attention";
import { renderManagement } from "@/test/management";
import { type FakeNotificationInstance, installFakeNotifications } from "@/test/notify";
import { testServer } from "@/test/server";

/**
 * Test RealtimeProvider ở tầng giả lập socket thật: đẩy JSON vào `onmessage` của
 * WebSocket giả, khẳng định hiệu ứng ở phía **REST** (số lần gọi handler) — cùng
 * cách lật ngược trừu tượng như server test dùng `tokio-tungstenite`.
 *
 * `notification` (M13) là sự kiện dễ quên nhất vì nó không thuộc một run: nếu
 * provider quên invalidate, tin chủ động của scheduler chỉ xuất hiện sau khi
 * người dùng tự tải lại trang.
 */

/** WebSocket giả mà test giữ được tham chiếu cuối để đẩy sự kiện server vào. */
let lastSocket: FakeWebSocket | null = null;

class FakeWebSocket {
  readyState = 1;
  /** Mọi frame client gửi lên — dùng để kiểm wire shape của `ClientMsg`. */
  sent: string[] = [];
  onopen: (() => void) | null = null;
  onmessage: ((event: { data: string }) => void) | null = null;
  onerror: (() => void) | null = null;
  onclose: (() => void) | null = null;

  constructor(_url: string) {
    lastSocket = this;
  }

  send(data: string): void {
    this.sent.push(data);
  }

  close(): void {
    this.onclose?.();
  }

  receive(message: unknown): void {
    this.onmessage?.({ data: JSON.stringify(message) as MessageEvent["data"] } as MessageEvent);
  }
}

/** Handler msw đếm lượt gọi — lượt gọi tăng là bằng chứng query được làm mới. */
function countingHandler(url: string, body: Parameters<typeof HttpResponse.json>[0]) {
  let calls = 0;
  return {
    handler: http.get(url, () => {
      calls += 1;
      return HttpResponse.json(body);
    }),
    calls: () => calls,
  };
}

/** Quan sát đúng ba query mà provider phải làm mới khi nhận `notification`. */
function Probe() {
  useQuery({ queryKey: queryKeys.sessions, queryFn: ({ signal }) => api.listSessions({}, signal) });
  useQuery({
    queryKey: queryKeys.messages(7),
    queryFn: ({ signal }) => api.listMessages(7, null, signal),
  });
  useQuery({ queryKey: queryKeys.skillDrafts, queryFn: ({ signal }) => api.listSkillDrafts(signal) });
  return null;
}

/** Quan sát query `/api/status` — banner restart (M31) phụ thuộc nó để tắt. */
function StatusProbe() {
  useQuery({ queryKey: queryKeys.status, queryFn: ({ signal }) => api.status(signal) });
  return null;
}

const STATUS_BODY = {
  version: "test",
  model: "fake-model",
  max_steps: 25,
  daily_token_budget: 1_000_000,
  tokens_used: 0,
  uptime_seconds: 1,
  channels: ["web"],
  restart: { required: false, reasons: [] },
};

describe("RealtimeProvider — notification (M13)", () => {
  beforeEach(() => {
    vi.stubGlobal("WebSocket", FakeWebSocket);
    lastSocket = null;
  });

  it("làm mới messages của session, sessions và skill drafts", async () => {
    const sessions = countingHandler("/api/sessions", { sessions: [] });
    const messages = countingHandler("/api/sessions/7/messages", { messages: [] });
    const drafts = countingHandler("/api/skills/drafts", { drafts: [] });
    testServer.use(sessions.handler, messages.handler, drafts.handler);

    renderManagement(
      <RealtimeProvider>
        <Probe />
      </RealtimeProvider>,
    );
    await waitFor(() => expect(lastSocket).not.toBeNull());
    lastSocket?.onopen?.();

    // Chờ lần fetch đầu xong để so sánh được số lượt trước/sau sự kiện.
    await waitFor(() => {
      expect(sessions.calls()).toBeGreaterThan(0);
      expect(messages.calls()).toBeGreaterThan(0);
      expect(drafts.calls()).toBeGreaterThan(0);
    });
    const before = { s: sessions.calls(), m: messages.calls(), d: drafts.calls() };

    lastSocket?.receive({ type: "notification", session_id: 7, message_id: 42 });

    await waitFor(() => {
      expect(messages.calls()).toBeGreaterThan(before.m);
      expect(sessions.calls()).toBeGreaterThan(before.s);
      expect(drafts.calls()).toBeGreaterThan(before.d);
    });
  });

  it("sự kiện quá trình (text_delta) không chạm REST", async () => {
    const sessions = countingHandler("/api/sessions", { sessions: [] });
    const messages = countingHandler("/api/sessions/7/messages", { messages: [] });
    const drafts = countingHandler("/api/skills/drafts", { drafts: [] });
    testServer.use(sessions.handler, messages.handler, drafts.handler);

    renderManagement(
      <RealtimeProvider>
        <Probe />
      </RealtimeProvider>,
    );
    await waitFor(() => expect(lastSocket).not.toBeNull());
    lastSocket?.onopen?.();
    await waitFor(() => expect(messages.calls()).toBeGreaterThan(0));
    const before = { s: sessions.calls(), m: messages.calls(), d: drafts.calls() };

    lastSocket?.receive({
      type: "text_delta",
      session_id: 7,
      run_id: "run-7",
      index: 0,
      reset: true,
      text: "chào",
    });

    // Cho React một nhịp để mọi invalidate (nếu có do lỗi) kịp phát sinh.
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(sessions.calls()).toBe(before.s);
    expect(messages.calls()).toBe(before.m);
    expect(drafts.calls()).toBe(before.d);
  });
});

/** Nút gọi `sendStart` với đúng tham số test cần kiểm trên wire. */
function StartButton({
  image,
  voice = false,
}: {
  image?: { media_type: string; data: string };
  voice?: boolean;
}) {
  const { sendStart } = useRealtime();
  return (
    <button type="button" onClick={() => sendStart(7, "nội dung", voice, image)}>
      send
    </button>
  );
}

describe("RealtimeProvider — gửi Start (gửi ảnh từ chat)", () => {
  beforeEach(() => {
    vi.stubGlobal("WebSocket", FakeWebSocket);
    lastSocket = null;
  });

  it("synthesizes microphone replies only when Freehand is enabled", async () => {
    setFreehandEnabled(false);
    const synthesize = vi.spyOn(api, "synthesize").mockRejectedValue(new Error("No test audio"));
    try {
      renderManagement(
        <RealtimeProvider>
          <StartButton voice />
        </RealtimeProvider>,
      );
      await waitFor(() => expect(lastSocket).not.toBeNull());
      lastSocket?.onopen?.();
      const button = screen.getByRole("button", { name: "send" });
      await userEvent.click(button);
      expect(lastSocket?.sent.some((frame) => frame.includes('"voice":true'))).toBe(true);
      lastSocket?.receive({ type: "final", session_id: 7, run_id: "run-1", message_id: 1, text: "First" });
      expect(synthesize).not.toHaveBeenCalled();

      setFreehandEnabled(true);
      await userEvent.click(button);
      lastSocket?.receive({ type: "final", session_id: 7, run_id: "run-2", message_id: 2, text: "Second" });
      expect(synthesize).toHaveBeenCalledExactlyOnceWith({ text: "Second" });
    } finally {
      synthesize.mockRestore();
      setFreehandEnabled(false);
    }
  });

  it("kèm ảnh: ClientMsg Start đúng shape ImageDto trên wire", async () => {
    const user = userEvent.setup();
    renderManagement(
      <RealtimeProvider>
        <StartButton image={{ media_type: "image/png", data: "QUJD" }} />
      </RealtimeProvider>,
    );
    await waitFor(() => expect(lastSocket).not.toBeNull());
    lastSocket?.onopen?.();

    await user.click(screen.getByRole("button", { name: "send" }));

    await waitFor(() => expect(lastSocket?.sent.length).toBeGreaterThan(0));
    const sent = JSON.parse(lastSocket?.sent[0] ?? "") as unknown;
    expect(sent).toEqual({
      type: "start",
      session_id: 7,
      text: "nội dung",
      voice: false,
      plan_mode: false,
      image: { media_type: "image/png", data: "QUJD" },
    });
  });

  it("lượt thường (không ảnh): wire không chứa khoá image", async () => {
    const user = userEvent.setup();
    renderManagement(
      <RealtimeProvider>
        <StartButton />
      </RealtimeProvider>,
    );
    await waitFor(() => expect(lastSocket).not.toBeNull());
    lastSocket?.onopen?.();

    await user.click(screen.getByRole("button", { name: "send" }));

    await waitFor(() => expect(lastSocket?.sent.length).toBeGreaterThan(0));
    const sent = JSON.parse(lastSocket?.sent[0] ?? "") as Record<string, unknown>;
    expect(Object.hasOwn(sent, "image")).toBe(false);
  });
});

describe("RealtimeProvider — banner restart realtime (M31)", () => {
  beforeEach(() => {
    vi.stubGlobal("WebSocket", FakeWebSocket);
    lastSocket = null;
  });

  it("WS nối lại xong bấm refetch /api/status NGAY, không chờ chu kỳ 30 giây", async () => {
    // Backoff nối lại (500ms + jitter) vẫn chạy theo real time nhờ
    // `shouldAdvanceTime` — MSW và `waitFor` không bị treo bởi fake timers.
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const status = countingHandler("/api/status", STATUS_BODY);
      testServer.use(status.handler);

      renderManagement(
        <RealtimeProvider>
          <StatusProbe />
        </RealtimeProvider>,
      );
      await waitFor(() => expect(lastSocket).not.toBeNull());
      lastSocket?.onopen?.();
      await waitFor(() => expect(status.calls()).toBeGreaterThan(0));
      const first = lastSocket;
      const before = status.calls();

      // Đứt kết nối (tiến trình cũ tắt êm) → ChatSocket xếp lại lịch nối.
      first?.close();
      // Nối lại đi qua timer backoff — chờ socket MỚI được tạo; đẩy sự kiện
      // lên socket cũ thì `awaitingSyncAfterReconnect` chưa set, reason sẽ
      // không phải "reconnect" và kịch bản trở nên vô nghĩa.
      await waitFor(() => expect(lastSocket).not.toBe(first));
      lastSocket?.onopen?.();
      lastSocket?.receive({ type: "sync", running: [], pending_confirms: [] });

      // Sync trên socket mới ⇒ reason "reconnect" ⇒ invalidate `status` ⇒
      // refetch ngay trong nhịp đó — tín hiệu để banner restart tắt realtime.
      await waitFor(() => expect(status.calls()).toBeGreaterThan(before));
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("RealtimeProvider — nhắc confirm đang treo khi rời tab (D32)", () => {
  let fake: ReturnType<typeof installFakeNotifications>;
  let attention: ReturnType<typeof installFakeAttention>;

  const confirmRequest: Extract<ServerMsg, { type: "confirm_request" }> = {
    type: "confirm_request",
    session_id: 7,
    run_id: "run-1",
    confirm_id: "c-1",
    prompt: "Viết file ghi-chu.md (9 dòng)",
    risk: "confirm",
    allow_session_option: true,
    allow_project_option: true,
    timeout_seconds: 300,
    role: null,
  };

  beforeEach(() => {
    vi.stubGlobal("WebSocket", FakeWebSocket);
    lastSocket = null;
    fake = installFakeNotifications();
    attention = installFakeAttention();
    fake.setPermission("granted");
    window.localStorage.setItem(NOTIFY_STORAGE_KEY, "1");
  });
  afterEach(() => {
    fake.restore();
    attention.restore();
    resetAudioContextForTests();
    window.localStorage.clear();
    useChatStore.getState().reset();
  });

  it("confirm đến khi đang nhìn tab: không bắn; rời tab thì được nhắc", async () => {
    // Luồng D32: gửi tin từ web, confirm đến nhanh khi tab còn hiển thị (hợp
    // lệ không bắn), người dùng chuyển sang Zed — nếu không nhắc lại thì run
    // treo đến timeout rồi tự DENY mà họ không hay biết.
    const visibilitySpy = vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
    const focusSpy = vi.spyOn(document, "hasFocus").mockReturnValue(true);
    try {
      renderManagement(
        <RealtimeProvider>
          <Probe />
        </RealtimeProvider>,
      );
      await waitFor(() => expect(lastSocket).not.toBeNull());
      lastSocket?.onopen?.();

      lastSocket?.receive(confirmRequest);
      // Đang nhìn tab: thẻ confirm đã hiện trước mắt — không bắn.
      expect(fake.instances).toHaveLength(0);
      expect(attention.spoken).toHaveLength(0);
      // Store phải đang giữ confirm pending để đường nhắc lại nhìn thấy nó.
      expect(useChatStore.getState().confirmsById["c-1"]?.resolution).toBe("pending");

      // Chuyển sang Zed: cửa sổ thu lại ⇒ visibilitychange + mất focus.
      visibilitySpy.mockReturnValue("hidden");
      focusSpy.mockReturnValue(false);
      document.dispatchEvent(new Event("visibilitychange"));

      await waitFor(() => expect(fake.instances).toHaveLength(1));
      const instance = fake.instances[0] as FakeNotificationInstance;
      // `useI18n` trong harness test mặc định tiếng Anh (DEFAULT_LANG).
      expect(instance.title).toBe("Confirmation required");
      expect(instance.tag).toBe("bean:confirm:c-1");
    } finally {
      visibilitySpy.mockRestore();
      focusSpy.mockRestore();
    }
  });

  it("đã nhắc khi sự kiện đến (tab ẩn) thì rời tab không bắn kép", async () => {
    const visibilitySpy = vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    const focusSpy = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    try {
      renderManagement(
        <RealtimeProvider>
          <Probe />
        </RealtimeProvider>,
      );
      await waitFor(() => expect(lastSocket).not.toBeNull());
      lastSocket?.onopen?.();

      // Tab ẩn: confirm bắn ngay tại thời điểm sự kiện đến.
      lastSocket?.receive(confirmRequest);
      await waitFor(() => expect(fake.instances).toHaveLength(1));

      // Rời tab lần nữa (blur) — confirm đã bắn thành công, không lặp.
      window.dispatchEvent(new Event("blur"));
      expect(fake.instances).toHaveLength(1);
    } finally {
      visibilitySpy.mockRestore();
      focusSpy.mockRestore();
    }
  });
});
