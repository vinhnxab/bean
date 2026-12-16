import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { HttpResponse, http } from "msw";
import { describe, expect, it } from "vitest";

import { HardwarePage } from "@/features/hardware/HardwarePage";
import { renderManagement } from "@/test/management";
import { HARDWARE_FIXTURE, testServer } from "@/test/server";

describe("HardwarePage", () => {
  it("nhóm unavailable hiện lý do, nhóm còn lại vẫn hiện số thật", async () => {
    renderManagement(<HardwarePage />);
    // GPU/nguồn/dịch vụ thiếu nguồn (container): lý do phải hiện đúng chuỗi server
    // trả — không bao giờ thay bằng số 0 giả (K26).
    expect(await screen.findByText("nvidia-smi not found")).toBeInTheDocument();
    expect(screen.getByText("no power supply class")).toBeInTheDocument();
    // CPU/RAM vẫn hiện số thật từ fixture.
    expect(screen.getByText("42%")).toBeInTheDocument();
    expect(screen.getByText("50%")).toBeInTheDocument();
  });

  it("nhiệt CPU ≥80°C màu cam", async () => {
    testServer.use(
      http.get("/api/hardware", () =>
        HttpResponse.json({
          ...HARDWARE_FIXTURE,
          snapshot: { ...HARDWARE_FIXTURE.snapshot, cpu: { ...HARDWARE_FIXTURE.snapshot.cpu, temp_c: 82 } },
        }),
      ),
    );
    renderManagement(<HardwarePage />);
    expect(await screen.findByText("42%")).toHaveClass("text-need");
  });

  it("nhiệt CPU ≥90°C màu đỏ", async () => {
    testServer.use(
      http.get("/api/hardware", () =>
        HttpResponse.json({
          ...HARDWARE_FIXTURE,
          snapshot: { ...HARDWARE_FIXTURE.snapshot, cpu: { ...HARDWARE_FIXTURE.snapshot.cpu, temp_c: 95 } },
        }),
      ),
    );
    renderManagement(<HardwarePage />);
    expect(await screen.findByText("42%")).toHaveClass("text-alert");
  });

  it("đĩa ≥85% màu cam, ≥95% màu đỏ", async () => {
    const withDiskPct = (used_pct: number) =>
      HttpResponse.json({
        ...HARDWARE_FIXTURE,
        snapshot: {
          ...HARDWARE_FIXTURE.snapshot,
          disks: {
            ...HARDWARE_FIXTURE.snapshot.disks,
            mounts: [{ ...HARDWARE_FIXTURE.snapshot.disks.mounts[0], used_pct }],
          },
        },
      });

    testServer.use(http.get("/api/hardware", () => withDiskPct(88)));
    renderManagement(<HardwarePage />);
    expect(await screen.findByText("88%")).toHaveClass("text-need");

    testServer.use(http.get("/api/hardware", () => withDiskPct(96)));
    renderManagement(<HardwarePage />);
    expect(await screen.findByText("96%")).toHaveClass("text-alert");
  });

  it("đổi metric và khoảng thời gian gọi đúng endpoint", async () => {
    const queries: string[] = [];
    testServer.use(
      http.get("/api/hardware/history", ({ request }) => {
        const params = new URL(request.url).searchParams;
        queries.push(params.toString());
        return HttpResponse.json({
          metric: params.get("metric") ?? "",
          scope: params.get("scope"),
          points: [
            { t: "2026-12-16T00:00:00Z", v: 40 },
            { t: "2026-12-16T00:01:00Z", v: 45 },
          ],
        });
      }),
    );
    const user = userEvent.setup();
    renderManagement(<HardwarePage />);
    expect(await screen.findByRole("figure", { name: "Trends" })).toBeInTheDocument();

    // Metric mặc định cpu_load, khoảng mặc định 60 phút, không có scope.
    await waitFor(() => expect(queries.length).toBeGreaterThan(0));
    expect(queries[0]).toContain("metric=cpu_load");
    expect(queries[0]).toContain("minutes=60");
    expect(queries[0]).not.toContain("scope=");

    // Chọn metric Đĩa → scope mount "/" được gửi kèm.
    await user.click(screen.getByRole("button", { name: "Disk" }));
    await waitFor(() => expect(queries.some((query) => query.includes("metric=disk_used_pct"))).toBe(true));
    const diskQuery = queries.find((query) => query.includes("metric=disk_used_pct"));
    expect(diskQuery).toContain("scope=%2F");

    // Đổi khoảng thời gian → minutes mới.
    await user.click(screen.getByRole("button", { name: "15 min" }));
    await waitFor(() => expect(queries.some((query) => query.includes("minutes=15"))).toBe(true));
  });

  it("huy hiệu firing và dải sự kiện theo severity", async () => {
    testServer.use(
      http.get("/api/hardware/alerts", () =>
        HttpResponse.json({
          firing: ["ram_used_pct::gt"],
          events: [
            {
              id: 1,
              rule_key: "ram_used_pct::gt",
              state: "firing",
              value: 93,
              severity: "high",
              message: "RAM 93% > 90% trong 300 giây",
              at: "2026-12-16T00:00:00Z",
            },
          ],
        }),
      ),
    );
    renderManagement(<HardwarePage />);
    expect(await screen.findByText("1 rules above threshold")).toBeInTheDocument();
    expect(screen.getByText("RAM 93% > 90% trong 300 giây")).toBeInTheDocument();
    // severity + state được dịch, không in chuỗi thô.
    expect(screen.getByText("High")).toBeInTheDocument();
    expect(screen.getByText("Firing")).toBeInTheDocument();
  });

  it("module tắt (404) hiện trạng thái tắt", async () => {
    testServer.use(
      http.get("/api/hardware", () =>
        HttpResponse.json({ code: "module_disabled", message: "hardware module disabled" }, { status: 404 }),
      ),
    );
    renderManagement(<HardwarePage />);
    expect(await screen.findByText("Hardware module is off")).toBeInTheDocument();
  });

  it("403 thiếu tag hiện trạng thái không có quyền", async () => {
    testServer.use(
      http.get("/api/hardware", () =>
        HttpResponse.json(
          { code: "hardware_read_required", message: "tag hardware-read required" },
          { status: 403 },
        ),
      ),
    );
    renderManagement(<HardwarePage />);
    expect(await screen.findByText("No hardware read permission")).toBeInTheDocument();
  });

  it("lỗi server hiện ErrorState với nút thử lại", async () => {
    testServer.use(
      http.get("/api/hardware", () => HttpResponse.json({ code: "boom", message: "no" }, { status: 500 })),
    );
    renderManagement(<HardwarePage />);
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Try again" })).toBeInTheDocument();
  });
});
