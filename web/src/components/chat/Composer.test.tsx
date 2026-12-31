import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { Composer } from "@/components/chat/Composer";
import { I18nProvider } from "@/i18n";

const NOOP = {
  onChange: () => {},
  onSubmit: () => {},
  onStop: () => {},
  canStop: false,
  stopping: false,
  disabled: false,
  sendError: false,
};

function renderComposer(props: Partial<React.ComponentProps<typeof Composer>> = {}) {
  return render(
    <I18nProvider>
      <Composer value="" {...NOOP} {...props} />
    </I18nProvider>,
  );
}

describe("Composer", () => {
  it("toggles the shared Freehand preference from the composer", async () => {
    window.localStorage.removeItem("bean.voice.freehand");
    try {
      renderComposer({ voiceEnabled: true, onVoice: vi.fn() });
      const button = screen.getByRole("button", { name: "Freehand" });
      expect(button).toHaveAttribute("aria-pressed", "false");
      await userEvent.click(button);
      expect(button).toHaveAttribute("aria-pressed", "true");
      expect(window.localStorage.getItem("bean.voice.freehand")).toBe("1");
      await userEvent.click(button);
      expect(button).toHaveAttribute("aria-pressed", "false");
    } finally {
      window.localStorage.removeItem("bean.voice.freehand");
    }
  });

  it("Enter gửi tin, Shift+Enter xuống dòng", async () => {
    const onSubmit = vi.fn();
    const user = userEvent.setup();
    renderComposer({ onSubmit });
    const box = screen.getByLabelText("Type your message…");

    await user.type(box, "xin chào");
    await user.keyboard("{Enter}");
    expect(onSubmit).toHaveBeenCalledTimes(1);

    await user.keyboard("{Shift>}{Enter}{/Shift}");
    expect(onSubmit).toHaveBeenCalledTimes(1);
  });

  it("Enter đang gõ tiếng Việt (IME) không được gửi tin", async () => {
    // Đây là lỗi mất dấu: khi người dùng gõ "xin chao" và bấm dấu hỏi, trình
    // duyệt báo `isComposing = true`. Gửi tin lúc đó sẽ cắt mất dấu.
    const onSubmit = vi.fn();
    const user = userEvent.setup();
    renderComposer({ onSubmit });
    const box = screen.getByLabelText("Type your message…");

    await user.type(box, "x");
    // Mô phỏng trạng thái IME: `keydown` có `isComposing = true`.
    const event = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    Object.defineProperty(event, "isComposing", { value: true });
    box.dispatchEvent(event);
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("nút gửi chỉ bật khi có nội dung và không bị khoá khi mất kết nối", () => {
    const { rerender } = renderComposer({ value: "   " });
    // Chỉ khoảng trắng không phải tin nhắn — nút vẫn tắt.
    expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();

    rerender(
      <I18nProvider>
        <Composer value="có nội dung" {...NOOP} />
      </I18nProvider>,
    );
    expect(screen.getByRole("button", { name: "Send" })).toBeEnabled();
  });

  it("khi đang chạy thì nút Dừng thay cho nút Gửi", () => {
    renderComposer({ value: "abc", canStop: true });
    expect(screen.queryByRole("button", { name: "Send" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Stop" })).toBeEnabled();
  });

  it("nút Dừng khoá lại khi đã gửi lệnh dừng", () => {
    renderComposer({ value: "abc", canStop: true, stopping: true });
    expect(screen.getByRole("button", { name: "Stopping…" })).toBeDisabled();
  });

  it("báo lỗi gửi bằng thông báo có vai trò alert", () => {
    renderComposer({ sendError: true });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Could not send the message. Check your connection and try again.",
    );
  });

  it("không render con trỏ con nhảy dòng — khung tự giãn", () => {
    renderComposer({ value: "một\nhai\nba" });
    const box = screen.getByLabelText("Type your message…");
    expect(box.className).toContain("resize-none");
  });

  it("paste ảnh vào ô soạn đưa vào đường đính kèm, paste chữ giữ hành vi mặc định", async () => {
    const onPickImage = vi.fn();
    const user = userEvent.setup();
    renderComposer({ onPickImage });
    const box = screen.getByLabelText("Type your message…");

    const image = new File([new Uint8Array([1])], "shot.png", { type: "image/png" });
    const imageEvent = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(imageEvent, "clipboardData", { value: { files: [image] } });
    box.dispatchEvent(imageEvent);
    expect(onPickImage).toHaveBeenCalledWith(image);

    const pdf = new File([new Uint8Array([1])], "doc.pdf", { type: "application/pdf" });
    const pdfEvent = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(pdfEvent, "clipboardData", { value: { files: [pdf] } });
    box.dispatchEvent(pdfEvent);
    expect(onPickImage).toHaveBeenCalledTimes(1);

    const textEvent = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(textEvent, "clipboardData", { value: { files: [] } });
    box.dispatchEvent(textEvent);
    await user.type(box, "x");
    expect(onPickImage).toHaveBeenCalledTimes(1);
  });

  it("chip preview ảnh: hiện thumbnail + nút xoá, bấm xoá gọi onRemoveImage", async () => {
    const onRemoveImage = vi.fn();
    const user = userEvent.setup();
    const { container } = renderComposer({
      imagePreview: "data:image/png;base64,QUJD",
      onRemoveImage,
    });
    expect(container.querySelector("img")).toHaveAttribute("src", "data:image/png;base64,QUJD");
    expect(screen.getByRole("button", { name: "Remove attached image" })).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Remove attached image" }));
    expect(onRemoveImage).toHaveBeenCalledTimes(1);
  });

  it("đang xử lý ảnh: chip hiện trạng thái chờ và nút gửi bị khoá", () => {
    renderComposer({ value: "xem ảnh này", imageBusy: true });
    expect(screen.getByText("Processing image…")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();
  });

  it("chỉ có ảnh không có chữ vẫn gửi được; nút đính kèm hiện đúng nhãn", () => {
    // Nút attach chỉ render khi có `onPickImage` — phải truyền để nhãn được kiểm.
    renderComposer({ value: "", imagePreview: "data:image/png;base64,QUJD", onPickImage: vi.fn() });
    expect(screen.getByRole("button", { name: "Send" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Attach an image" })).toBeInTheDocument();
  });

  it("chỉ báo context hiện khi có dữ liệu, ẩn khi không truyền", () => {
    const withUsage = renderComposer({
      value: "",
      contextUsage: { used_tokens: 80_000, budget_tokens: 100_000 },
    });
    expect(screen.getByRole("status")).toHaveTextContent("20% context left");
    withUsage.unmount();

    renderComposer({ value: "" });
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });
});
