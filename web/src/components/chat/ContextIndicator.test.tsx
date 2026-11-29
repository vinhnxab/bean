import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { ContextIndicator } from "@/components/chat/ContextIndicator";
import { I18nProvider } from "@/i18n";

function renderIndicator(usedTokens: number, budgetTokens: number) {
  return render(
    <I18nProvider>
      <ContextIndicator usedTokens={usedTokens} budgetTokens={budgetTokens} />
    </I18nProvider>,
  );
}

describe("ContextIndicator", () => {
  it("hiển thị phần trăm còn lại từ used/budget", () => {
    renderIndicator(30_000, 100_000);
    expect(screen.getByRole("status").textContent).toBe("70% context left");
  });

  it("đổi màu theo ngưỡng 50%/20% qua data-tone", () => {
    const { rerender } = renderIndicator(10_000, 100_000);
    expect(screen.getByRole("status").getAttribute("data-tone")).toBe("muted");

    rerender(
      <I18nProvider>
        <ContextIndicator usedTokens={60_000} budgetTokens={100_000} />
      </I18nProvider>,
    );
    expect(screen.getByRole("status").getAttribute("data-tone")).toBe("warn");

    rerender(
      <I18nProvider>
        <ContextIndicator usedTokens={95_000} budgetTokens={100_000} />
      </I18nProvider>,
    );
    expect(screen.getByRole("status").getAttribute("data-tone")).toBe("alert");
    expect(screen.getByRole("status").textContent).toBe("5% context left");
  });
});
