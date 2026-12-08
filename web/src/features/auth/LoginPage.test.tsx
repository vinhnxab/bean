import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { HttpResponse, http } from "msw";
import { MemoryRouter, Route, Routes } from "react-router";
import { afterEach, describe, expect, it, vi } from "vitest";

import { LoginPage } from "@/features/auth/LoginPage";
import { I18nProvider } from "@/i18n";
import { ThemeProvider } from "@/lib/theme";
import { testServer } from "@/test/server";

// Animation thời gian thực (nở nút 1.15s, thoát thẻ 650ms) nằm trong CSS — jsdom
// không chạy stylesheet nên không assert được hiệu ứng pixel; test chốt phần
// logic: class/state/điều kiện bật tắt, thứ tự phase và nhịp điều hướng.
afterEach(() => vi.useRealTimers());

function renderLogin() {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={queryClient}>
      <ThemeProvider>
        <I18nProvider>
          <MemoryRouter initialEntries={["/login"]}>
            <Routes>
              <Route path="/login" element={<LoginPage />} />
              <Route path="/" element={<p>APP-MAIN</p>} />
            </Routes>
          </MemoryRouter>
        </I18nProvider>
      </ThemeProvider>
    </QueryClientProvider>,
  );
}

describe("LoginPage — dot-to-button reveal", () => {
  it("mật khẩu trống: nút ẩn, không bấm được, không tự nhận focus", () => {
    renderLogin();

    // aria-hidden của ô chứa nút loại nút khỏi cây a11y → phải query `hidden`.
    const button = screen.getByRole("button", { name: "Sign in", hidden: true });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute("tabindex", "-1");
    expect(button.closest(".login-slot")).not.toHaveClass("is-visible");
    expect(button).not.toHaveFocus();
  });

  it("nhập mật khẩu: ô nút mở, nút bật được; xoá thì ô đóng lại", async () => {
    const user = userEvent.setup();
    renderLogin();
    const input = screen.getByLabelText("Password");
    const button = screen.getByRole("button", { name: "Sign in", hidden: true });

    await user.type(input, "mat-khau");
    expect(button.closest(".login-slot")).toHaveClass("is-visible");
    expect(button).toBeEnabled();
    expect(button).toHaveAttribute("tabindex", "0");

    await user.clear(input);
    expect(button.closest(".login-slot")).not.toHaveClass("is-visible");
    expect(button).toBeDisabled();
  });

  it("đăng nhập thành công: spinner + khoá form, thẻ thoát rồi mới điều hướng", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    testServer.use(http.post("/api/auth/login", () => HttpResponse.json({ user_id: "web:admin" })));
    renderLogin();
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Password"), "mat-khau");
    await user.click(screen.getByRole("button", { name: "Sign in" }));

    expect(await screen.findByText("Signing in…")).toBeInTheDocument();
    expect(screen.getByLabelText("Password")).toBeDisabled();

    // Phase `transitioning`: thẻ còn mount 650ms cho animation thoát, sau đó
    // mới điều hướng — điều hướng sớm hơn là mất hiệu ứng (lỗi phổ biến).
    expect(screen.queryByText("APP-MAIN")).not.toBeInTheDocument();
    act(() => vi.advanceTimersByTime(700));
    expect(screen.getByText("APP-MAIN")).toBeInTheDocument();
  });

  it("sai mật khẩu: lỗi chung chung, quay về phase login và form nhập lại được", async () => {
    testServer.use(
      http.post("/api/auth/login", () =>
        HttpResponse.json({ code: "invalid", message: "no" }, { status: 401 }),
      ),
    );
    renderLogin();
    const user = userEvent.setup();
    await user.type(screen.getByLabelText("Password"), "sai");
    await user.click(screen.getByRole("button", { name: "Sign in" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(/not correct/i);
    expect(screen.getByLabelText("Password")).toBeEnabled();
    expect(screen.getByRole("button", { name: "Sign in" })).toBeEnabled();
  });
});
