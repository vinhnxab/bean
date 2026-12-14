import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { HttpResponse, http } from "msw";
import { Route, Routes } from "react-router";
import { describe, expect, it } from "vitest";
import type { SettingDto } from "@/features/settings/queries";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { renderManagement } from "@/test/management";
import { testServer } from "@/test/server";

function mkRow(overrides: Partial<SettingDto> & Pick<SettingDto, "key" | "value" | "kind">): SettingDto {
  return {
    source: "bean.toml",
    tier: "A",
    apply: "hot",
    editable_in_ui: true,
    pending: false,
    desc_vi: overrides.key,
    desc_en: overrides.key,
    ...overrides,
  };
}

function renderGeneral() {
  return renderManagement(
    <Routes>
      <Route path="/settings/:section" element={<SettingsPage />} />
      <Route path="*" element={<div>fallback</div>} />
    </Routes>,
    ["/settings/general"],
  );
}

function mockSettings(rows: SettingDto[], writable = true) {
  testServer.use(http.get("/api/settings", () => HttpResponse.json({ settings: rows, writable })));
}

describe("GeneralPanel — khoá tầng A chưa có panel riêng (M29)", () => {
  it("hiển thị các khoá theo mô tả + giá trị hiệu lực; nút Lưu ẩn khi chưa đổi", async () => {
    mockSettings([
      mkRow({
        key: "security.daily_token_budget",
        value: "20000000",
        kind: "u64",
        desc_en: "Daily token budget",
      }),
      mkRow({
        key: "agent.timezone",
        value: "Asia/Ho_Chi_Minh",
        kind: "str",
        desc_en: "Agent timezone",
      }),
    ]);
    renderGeneral();

    const budgetInput = (await screen.findByLabelText("Daily token budget")) as HTMLInputElement;
    expect(budgetInput.value).toBe("20000000");
    expect(screen.getByLabelText("Agent timezone")).toHaveValue("Asia/Ho_Chi_Minh");

    const row = screen.getByTestId("general-row-security.daily_token_budget");
    expect(within(row).getByText("bean.toml")).toBeInTheDocument();
    // Chưa đổi gì → nút Lưu ẩn (ẩn thay vì disable).
    expect(
      within(row).queryByRole("button", { name: "Save: security.daily_token_budget" }),
    ).not.toBeInTheDocument();
  });

  it("sửa ngân sách rồi Lưu: PATCH đúng {key, value}, hiện 'Saved' sau khi refetch", async () => {
    const user = userEvent.setup();
    let budget = "20000000";
    const sent: Array<{ key: string; value: string }> = [];
    // GET đọc `budget` ĐỘNG lúc phản hồi (không chốt giá trị lúc dựng row) —
    // sau khi PATCH cập nhật `budget`, refetch phải trả về giá trị mới.
    testServer.use(
      http.get("/api/settings", () =>
        HttpResponse.json({
          settings: [
            mkRow({
              key: "security.daily_token_budget",
              value: budget,
              kind: "u64",
              desc_en: "Daily token budget",
            }),
          ],
          writable: true,
        }),
      ),
    );
    testServer.use(
      http.patch("/api/settings", async ({ request }) => {
        const body = (await request.json()) as { key: string; value: string };
        sent.push(body);
        budget = body.value;
        return HttpResponse.json({
          key: body.key,
          apply: "hot",
          source: "bean.toml",
          restart_required: false,
        });
      }),
    );
    renderGeneral();

    const input = await screen.findByLabelText("Daily token budget");
    // Nhập bằng fireEvent.change thay vì gõ từng ký tự: userEvent.type từng làm
    // rơi ký tự khi test chạy song song (cùng nguyên nhân với TasksPage.test).
    fireEvent.change(input, { target: { value: "25000000" } });
    await user.click(screen.getByRole("button", { name: "Save: security.daily_token_budget" }));

    await waitFor(() => expect(sent).toEqual([{ key: "security.daily_token_budget", value: "25000000" }]));
    // Sau refetch: giá trị mới hiển thị và nhãn "Saved" xuất hiện.
    await waitFor(() =>
      expect((screen.getByLabelText("Daily token budget") as HTMLInputElement).value).toBe("25000000"),
    );
    expect(await screen.findByText("Saved")).toBeInTheDocument();
  });

  it("giá trị không hợp lệ: 422 hiện thông báo server ngay dưới hàng, giữ nguyên bản nháp", async () => {
    const user = userEvent.setup();
    mockSettings([
      mkRow({
        key: "security.daily_token_budget",
        value: "20000000",
        kind: "u64",
        desc_en: "Daily token budget",
      }),
    ]);
    testServer.use(
      http.patch("/api/settings", () =>
        HttpResponse.json({ code: "invalid_value", message: "cần số nguyên" }, { status: 422 }),
      ),
    );
    renderGeneral();

    const input = await screen.findByLabelText("Daily token budget");
    fireEvent.change(input, { target: { value: "abc" } });
    await user.click(screen.getByRole("button", { name: "Save: security.daily_token_budget" }));

    expect(await screen.findByText("cần số nguyên")).toBeInTheDocument();
    // Bản nháp giữ lại để người dùng sửa tiếp.
    expect((screen.getByLabelText("Daily token budget") as HTMLInputElement).value).toBe("abc");
  });

  it("hàng bool: gạt switch là PATCH ngay, không cần bấm Lưu", async () => {
    const user = userEvent.setup();
    const sent: Array<{ key: string; value: string }> = [];
    mockSettings([
      mkRow({
        key: "learning.enabled",
        value: "true",
        kind: "bool",
        desc_en: "Learning loop enabled",
      }),
    ]);
    testServer.use(
      http.patch("/api/settings", async ({ request }) => {
        sent.push((await request.json()) as { key: string; value: string });
        return HttpResponse.json({
          key: "learning.enabled",
          apply: "hot",
          source: "bean.toml",
          restart_required: false,
        });
      }),
    );
    renderGeneral();

    const toggle = await screen.findByRole("switch", { name: "Learning loop enabled" });
    expect(toggle).toBeChecked();
    await user.click(toggle);

    await waitFor(() => expect(sent).toEqual([{ key: "learning.enabled", value: "false" }]));
  });

  it("writable = false: khoá toàn bộ ô nhập và hiện ghi chú chỉ xem", async () => {
    mockSettings(
      [
        mkRow({
          key: "security.daily_token_budget",
          value: "20000000",
          kind: "u64",
          desc_en: "Daily token budget",
        }),
      ],
      false,
    );
    renderGeneral();

    expect(await screen.findByText(/view only/)).toBeInTheDocument();
    expect(screen.getByLabelText("Daily token budget")).toBeDisabled();
    // Chỉ xem: nút Lưu không bao giờ xuất hiện.
    expect(
      screen.queryByRole("button", { name: "Save: security.daily_token_budget" }),
    ).not.toBeInTheDocument();
  });
});
