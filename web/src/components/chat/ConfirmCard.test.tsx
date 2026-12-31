import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ConfirmCard } from "@/components/chat/ConfirmCard";
import { I18nProvider } from "@/i18n";
import type { ConfirmState } from "@/store/chat";

function pendingConfirm(overrides: Partial<ConfirmState> = {}): ConfirmState {
  return {
    confirm_id: "confirm-1",
    session_id: 7,
    run_id: "run-1",
    prompt: 'run_shell --command "rm -rf /tmp/demo"',
    risk: "confirm",
    allow_session_option: true,
    allow_project_option: true,
    timeout_seconds: 2,
    role: null,
    receivedAt: Date.now(),
    resolution: "pending",
    ...overrides,
  };
}

afterEach(() => vi.useRealTimers());

describe("ConfirmCard", () => {
  it("hiển thị hành động đầy đủ, risk và ẩn tuỳ chọn session với Dangerous", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ risk: "dangerous", allow_session_option: true })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    expect(screen.getByText(/rm -rf \/tmp\/demo/)).toBeInTheDocument();
    expect(screen.getByText("Dangerous")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Allow for this session" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Allow" })).not.toHaveFocus();
  });

  it("đếm ngược, khoá sau khi hết hạn và không tự focus nút cho phép", () => {
    vi.useFakeTimers();
    const onExpire = vi.fn();
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ timeout_seconds: 1 })}
          onDecision={vi.fn()}
          onExpire={onExpire}
        />
      </I18nProvider>,
    );

    expect(screen.getByRole("button", { name: "Allow" })).not.toHaveFocus();
    act(() => vi.advanceTimersByTime(1_100));
    expect(onExpire).toHaveBeenCalledWith("confirm-1");
  });

  it("khoá toàn bộ nút sau khi đã resolve", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ resolution: "allowed", purpose: "Review workspace action" })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    expect(screen.getByText("Allowed")).toHaveClass("sr-only");
    expect(screen.getByText("Review workspace action")).toHaveClass("text-live");
    expect(screen.queryByRole("button", { name: "Allow" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Deny" })).not.toBeInTheDocument();
  });

  it("uses a muted title and no visible status row for an expired confirmation", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ resolution: "expired", purpose: "Review expired action" })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );
    expect(screen.getByRole("status")).toHaveClass("sr-only");
    expect(screen.getByText("Review expired action")).toHaveClass("text-ink-muted");
    expect(screen.queryByRole("button", { name: "Allow" })).not.toBeInTheDocument();
  });

  it("tô màu dòng diff: + xanh, - đỏ, header mờ (D27)", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({
            prompt:
              "write_file path=ghi-chu.md — ghi đè (1 dòng → 1 dòng)\n" +
              "--- a/ghi-chu.md\n+++ b/ghi-chu.md\n" +
              "@@ -1,1 +1,1 @@\n-dòng cũ\n+dòng mới",
          })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    expect(screen.getByText("+dòng mới")).toHaveClass("text-live");
    expect(screen.getByText("-dòng cũ")).toHaveClass("text-alert");
    expect(screen.getByText("@@ -1,1 +1,1 @@")).toHaveClass("text-ink-muted");
    expect(screen.getByText("--- a/ghi-chu.md")).toHaveClass("text-ink-muted");
  });

  it("không tô màu phần mô tả phía trước khối diff", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({
            prompt:
              "write_file path=a.md — tạo file mới (1 dòng)\n" +
              "--- a/a.md\n+++ b/a.md\n@@ -0,0 +1,1 @@\n+hello",
          })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    const description = screen.getByText(/tạo file mới/);
    expect(description.className).not.toContain("text-live");
    expect(description.className).not.toContain("text-alert");
    expect(screen.getByText("+hello")).toHaveClass("text-live");
  });

  it("prompt không có diff (run_shell) hiển thị nguyên văn không span màu", () => {
    render(
      <I18nProvider>
        <ConfirmCard confirm={pendingConfirm()} onDecision={vi.fn()} onExpire={vi.fn()} />
      </I18nProvider>,
    );

    const pre = screen.getByText(/rm -rf \/tmp\/demo/);
    expect(pre.querySelector("span")).toBeNull();
  });

  it("thẻ đã resolve tự thu gọn: ẩn nguyên văn, còn dòng nhận diện và trạng thái", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({
            resolution: "allowed",
            prompt: "write_file path=ghi-chu.md\n--- a/ghi-chu.md\n+++ b/ghi-chu.md\n@@ -1 +1 @@\n-cũ\n+mới",
          })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    // Chỉ còn dòng đầu của prompt; khối diff và nhãn "Hành động" biến mất.
    expect(screen.getByText("write_file path=ghi-chu.md")).toBeInTheDocument();
    expect(screen.queryByText(/--- a\/ghi-chu\.md/)).not.toBeInTheDocument();
    expect(screen.queryByText("Action")).not.toBeInTheDocument();
    expect(screen.getByText("Allowed")).toHaveClass("sr-only");
    expect(screen.getByText("Confirmation required")).toBeInTheDocument();
  });

  it("bấm tiêu đề mở lại nguyên văn của thẻ đã resolve, bấm nữa thu lại", async () => {
    const user = userEvent.setup();
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({
            resolution: "denied",
            prompt: "write_file path=ghi-chu.md\n--- a/ghi-chu.md\n+++ b/ghi-chu.md\n@@ -1 +1 @@\n-cũ\n+mới",
          })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    const toggle = screen.getByRole("button", { name: "Write file" });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    await user.click(toggle);

    expect(screen.getByText(/--- a\/ghi-chu\.md/)).toBeInTheDocument();
    expect(toggle).toHaveAttribute("aria-expanded", "true");

    await user.click(toggle);
    expect(screen.queryByText(/--- a\/ghi-chu\.md/)).not.toBeInTheDocument();
  });

  it("thẻ đang chờ mở mặc định; thu gọn bằng tay vẫn giữ nút và đếm ngược", async () => {
    const user = userEvent.setup();
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({
            prompt: "write_file path=ghi-chu.md\n--- a/ghi-chu.md\n+++ b/ghi-chu.md\n@@ -1 +1 @@\n-cũ\n+mới",
          })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    const toggle = screen.getByRole("button", { name: "Write file" });
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByText(/--- a\/ghi-chu\.md/)).toBeInTheDocument();

    await user.click(toggle);
    expect(screen.queryByText(/--- a\/ghi-chu\.md/)).not.toBeInTheDocument();
    // An toàn: thu gọn không mất nút quyết định và đồng hồ đếm ngược.
    expect(screen.getByRole("button", { name: "Allow" })).toBeInTheDocument();
    expect(screen.getByText(/Expires in/)).toBeInTheDocument();
  });

  it("(D32) hiện nút 'Always allow (project)' và gửi allow_in_project khi bấm", async () => {
    const user = userEvent.setup();
    const onDecision = vi.fn();
    render(
      <I18nProvider>
        <ConfirmCard confirm={pendingConfirm()} onDecision={onDecision} onExpire={vi.fn()} />
      </I18nProvider>,
    );

    const projectButton = screen.getByRole("button", { name: "Always allow (project)" });
    await user.click(projectButton);
    expect(onDecision).toHaveBeenCalledWith("allow_in_project");
  });

  it("(D32) ẩn nút project khi server báo allow_project_option = false", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ allow_project_option: false })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    expect(screen.queryByRole("button", { name: "Always allow (project)" })).not.toBeInTheDocument();
  });

  it("tiêu đề giải thích hành động theo tool; tool lạ rơi về tiêu đề chung", () => {
    render(
      <I18nProvider>
        <ConfirmCard confirm={pendingConfirm()} onDecision={vi.fn()} onExpire={vi.fn()} />
      </I18nProvider>,
    );

    // run_shell ⇒ nhãn riêng giải thích lệnh bên trong làm gì.
    expect(screen.getByRole("button", { name: "Run shell command" })).toBeInTheDocument();
  });

  it("tool không nằm trong sổ nhãn dùng tiêu đề chung", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ prompt: "mcp__abc__viet_thu tham_số=1" })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    expect(screen.getByRole("button", { name: "Action confirmation required" })).toBeInTheDocument();
  });

  it("run_shell đọc command= và giải thích theo chương trình chính", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ prompt: "run_shell command=ls -la; timeout_seconds=30" })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    expect(
      screen.getByRole("button", { name: "Run shell command — list files and directories" }),
    ).toBeInTheDocument();
  });

  it("run_shell với git đọc thêm subcommand", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ prompt: "run_shell command=git status --short" })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    expect(
      screen.getByRole("button", { name: "Run git command — show working tree status" }),
    ).toBeInTheDocument();
  });

  it("run_shell chương trình lạ hiện nguyên tên, không bịa ý nghĩa", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ prompt: "run_shell command=/usr/local/bin/myscript --go" })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    expect(screen.getByRole("button", { name: "Run shell command — myscript" })).toBeInTheDocument();
  });

  it("run_shell command=git -C … (flag trước subcommand) rơi về nhãn git chung", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ prompt: "run_shell command=git -C /repo push" })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    expect(screen.getByRole("button", { name: "Run git command" })).toBeInTheDocument();
  });

  it("(D32) ẩn nút project với Dangerous kể cả khi server báo được phép", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ risk: "dangerous" })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );

    expect(screen.queryByRole("button", { name: "Always allow (project)" })).not.toBeInTheDocument();
    // Nút session cũng ẩn với Dangerous — rào chắn cũ giữ nguyên.
    expect(screen.queryByRole("button", { name: "Allow for this session" })).not.toBeInTheDocument();
  });
});

describe("ConfirmCard purpose (D50.1)", () => {
  it("ưu tiên purpose do model viết làm tiêu đề, thay nhãn theo tool", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({
            prompt: "run_shell command=ls -la; timeout_seconds=30",
            purpose: "Liệt kê file trong thư mục để xem cấu trúc dự án.",
          })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );
    expect(screen.getByText("Liệt kê file trong thư mục để xem cấu trúc dự án.")).toBeInTheDocument();
    // Nhãn suy từ dictionary không còn xuất hiện khi có purpose.
    expect(screen.queryByText(/List files/)).not.toBeInTheDocument();
  });

  it("thu gọn khoảng trắng thừa trong purpose", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ purpose: "Ghi   file\n  cấu hình." })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );
    expect(screen.getByText("Ghi file cấu hình.")).toBeInTheDocument();
  });

  it("không có purpose thì rơi về nhãn theo tool như trước", () => {
    render(
      <I18nProvider>
        <ConfirmCard
          confirm={pendingConfirm({ prompt: "write_file path=ghi-chu.md" })}
          onDecision={vi.fn()}
          onExpire={vi.fn()}
        />
      </I18nProvider>,
    );
    // Nhãn write_file theo dictionary tiếng Anh.
    expect(screen.getByText(/Write/)).toBeInTheDocument();
  });
});
