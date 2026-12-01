import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { HttpResponse, http } from "msw";
import { Route, Routes } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ChatPage } from "@/features/chat/ChatPage";
import { RealtimeProvider } from "@/features/chat/RealtimeProvider";
import { MAX_IMAGE_FILE_BYTES } from "@/lib/image";
import { renderManagement } from "@/test/management";
import { testServer } from "@/test/server";

/**
 * Test flow "gửi ảnh từ chat" ở tầng màn hình: render ChatPage thật với WebSocket
 * giả ghi lại mọi frame client gửi — khẳng định ảnh qua được cả chuỗi
 * chọn/paste → chuẩn bị → chip preview → Start trên wire đúng shape `ImageDto`.
 */

let lastSocket: FakeWebSocket | null = null;

class FakeWebSocket {
  readyState = 1;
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
}

/** PNG nhỏ (passthrough): FileReader của jsdom đọc được, không cần canvas. */
const PNG_BYTES = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]);
const PNG_BASE64 = btoa(String.fromCodePoint(...PNG_BYTES));

function pngFile(sizeOverride?: number): File {
  const file = new File([PNG_BYTES], "shot.png", { type: "image/png" });
  if (sizeOverride !== undefined) {
    Object.defineProperty(file, "size", { value: sizeOverride });
  }
  return file;
}

async function openChatSession() {
  const user = userEvent.setup();
  // renderManagement không bọc RealtimeProvider (app thật bọc nó trong App.tsx
  // quanh router) — bọc tại đây để ChatSession dùng được `useRealtime`.
  renderManagement(
    <RealtimeProvider>
      <Routes>
        <Route path="/sessions/:sessionId" element={<ChatPage />} />
      </Routes>
    </RealtimeProvider>,
    ["/sessions/7"],
  );
  await waitFor(() => expect(lastSocket).not.toBeNull());
  lastSocket?.onopen?.();
  const box = await screen.findByLabelText("Type your message…");
  const input = document.querySelector('input[type="file"]') as HTMLInputElement;
  return { user, box, input };
}

/** Frame `start` đầu tiên client đã gửi lên wire (nếu có). */
function sentStartFrame(): Record<string, unknown> | undefined {
  return (lastSocket?.sent ?? [])
    .map((raw) => JSON.parse(raw) as Record<string, unknown>)
    .find((frame) => frame.type === "start");
}

describe("ChatPage — gửi ảnh từ chat", () => {
  beforeEach(() => {
    vi.stubGlobal("WebSocket", FakeWebSocket);
    lastSocket = null;
    testServer.use(http.get("/api/sessions/7/messages", () => HttpResponse.json({ messages: [] })));
  });

  it("chọn ảnh: chip preview hiện ra và xoá được", async () => {
    const { user, input } = await openChatSession();

    await user.upload(input, pngFile());
    const remove = await screen.findByRole("button", { name: "Remove attached image" });
    expect(remove).toBeInTheDocument();

    await user.click(remove);
    expect(screen.queryByRole("button", { name: "Remove attached image" })).not.toBeInTheDocument();
  });

  it("gửi tin kèm ảnh: Start trên wire đúng shape ImageDto, base64 không có prefix", async () => {
    const { user, box, input } = await openChatSession();

    await user.upload(input, pngFile());
    await screen.findByRole("button", { name: "Remove attached image" });
    await user.type(box, "ảnh này là gì");
    await user.keyboard("{Enter}");

    await waitFor(() => expect(sentStartFrame()).toBeDefined());
    expect(sentStartFrame()).toEqual({
      type: "start",
      session_id: 7,
      text: "ảnh này là gì",
      voice: false,
      plan_mode: false,
      image: { media_type: "image/png", data: PNG_BASE64 },
    });
    // Sau gửi, chip ảnh phải biến mất (state được clear cùng text).
    expect(screen.queryByRole("button", { name: "Remove attached image" })).not.toBeInTheDocument();
  });

  it("chỉ ảnh không có chữ: Enter vẫn gửi được", async () => {
    const { user, box, input } = await openChatSession();

    await user.upload(input, pngFile());
    await screen.findByRole("button", { name: "Remove attached image" });
    // userEvent.upload đang giữ focus trên input file — Enter phải bắn vào ô soạn.
    await user.click(box);
    await user.keyboard("{Enter}");

    await waitFor(() => expect(sentStartFrame()).toBeDefined());
    expect(sentStartFrame()).toMatchObject({
      text: "",
      image: { media_type: "image/png", data: PNG_BASE64 },
    });
  });

  it("ảnh quá lớn: hiện lỗi, không có chip và không gửi được", async () => {
    const { user, box, input } = await openChatSession();

    await user.upload(input, pngFile(MAX_IMAGE_FILE_BYTES + 1));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The image is too large — choose a smaller one.",
    );
    expect(screen.queryByRole("button", { name: "Remove attached image" })).not.toBeInTheDocument();

    await user.click(box);
    await user.keyboard("{Enter}");
    // Cho React một nhịp: nếu có gửi (sai) thì frame `start` phải xuất hiện.
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(sentStartFrame()).toBeUndefined();
  });
});

describe("ChatPage — phản hồi tức thì (optimistic + streaming)", () => {
  beforeEach(() => {
    vi.stubGlobal("WebSocket", FakeWebSocket);
    lastSocket = null;
    testServer.use(http.get("/api/sessions/7/messages", () => HttpResponse.json({ messages: [] })));
  });

  async function sendText(user: ReturnType<typeof userEvent.setup>, box: HTMLElement, text: string) {
    await user.type(box, text);
    await user.keyboard("{Enter}");
    await waitFor(() => expect(sentStartFrame()).toBeDefined());
  }

  function serverFrame(frame: Record<string, unknown>) {
    lastSocket?.onmessage?.({ data: JSON.stringify(frame) });
  }

  it("tin user hiện NGAY khi gửi (optimistic), không đợi server", async () => {
    const { user, box } = await openChatSession();
    await sendText(user, box, "kiểm tra optimistic");

    // Không có bất kỳ sự kiện server nào — tin vẫn phải hiện cùng pill thinking.
    expect(screen.getByText("kiểm tra optimistic")).toBeInTheDocument();
    expect(screen.getByText("Thinking…")).toBeInTheDocument();
  });

  it("text_delta: chữ hiện dần trong bubble live", async () => {
    const { user, box } = await openChatSession();
    await sendText(user, box, "kể chuyện");

    serverFrame({ type: "text_delta", session_id: 7, run_id: "r1", text: "Bản nháp", index: 0, reset: true });
    expect(await screen.findByText("Bản nháp")).toBeInTheDocument();

    serverFrame({
      type: "text_delta",
      session_id: 7,
      run_id: "r1",
      text: " đang chạy",
      index: 1,
      reset: false,
    });
    expect(await screen.findByText("Bản nháp đang chạy")).toBeInTheDocument();
  });

  it("final: bubble live nhường chỗ cho lịch sử REST, không nhân đôi tin", async () => {
    // Trình tự thật: lúc gửi, lịch sử CHƯA có tin của lượt này (afterId = mốc
    // cũ); chỉ sau `final` server mới lưu và REST trả về bản thật với id mới
    // lớn hơn mốc. Cờ `saved` mô phỏng đúng thứ tự đó — nếu trả lịch sử có sẵn
    // ngay từ fetch đầu thì afterId sẽ chốt nhầm và dedupe không bao giờ khớp.
    let saved = false;
    testServer.use(
      http.get("/api/sessions/7/messages", () =>
        HttpResponse.json({
          messages: saved
            ? [
                {
                  id: 13,
                  session_id: 7,
                  seq: 1,
                  message: { role: "user", text: "kể chuyện" },
                  created_at: "2026-11-29T00:00:00Z",
                },
                {
                  id: 14,
                  session_id: 7,
                  seq: 2,
                  message: { role: "assistant", text: "Câu trả lời cuối cùng" },
                  created_at: "2026-11-29T00:00:10Z",
                },
              ]
            : [],
        }),
      ),
    );
    const { user, box } = await openChatSession();
    await sendText(user, box, "kể chuyện");

    serverFrame({ type: "text_delta", session_id: 7, run_id: "r1", text: "Bản nháp", index: 0, reset: true });
    expect(await screen.findByText("Bản nháp")).toBeInTheDocument();

    // Wire thật (M27) luôn kèm `text` trong frame `final` — thiếu là frame sai shape.
    saved = true;
    serverFrame({
      type: "final",
      session_id: 7,
      run_id: "r1",
      message_id: 14,
      text: "Câu trả lời cuối cùng",
    });

    // Bản nháp biến mất (run xoá), câu trả lời thật từ REST xuất hiện.
    await waitFor(() => expect(screen.queryByText("Bản nháp")).not.toBeInTheDocument());
    expect(await screen.findByText("Câu trả lời cuối cùng")).toBeInTheDocument();
    // Tin user chỉ hiện MỘT lần: optimistic đã nhường cho bản trong lịch sử.
    expect(screen.getAllByText("kể chuyện")).toHaveLength(1);
  });
});
