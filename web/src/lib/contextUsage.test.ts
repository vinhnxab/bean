import { describe, expect, it } from "vitest";

import { contextLeftPercent, contextLeftTone } from "@/lib/contextUsage";

describe("contextLeftPercent", () => {
  it("tính phần trăm còn lại và làm tròn xuống", () => {
    expect(contextLeftPercent(0, 100_000)).toBe(100);
    expect(contextLeftPercent(50_000, 100_000)).toBe(50);
    expect(contextLeftPercent(80_000, 100_000)).toBe(20);
    // 7% còn lại phải là 7 chứ không phải làm tròn lên 8.
    expect(contextLeftPercent(93_000, 100_000)).toBe(7);
  });

  it("vượt ngân sách thì chặn về 0, không âm", () => {
    expect(contextLeftPercent(150_000, 100_000)).toBe(0);
    expect(contextLeftPercent(-1, 100_000)).toBe(100);
  });

  it("ngân sách vô hiệu (0, âm, NaN) coi như chưa dùng gì — không hiện 0% gây hoảng", () => {
    expect(contextLeftPercent(1_000, 0)).toBe(100);
    expect(contextLeftPercent(1_000, -5)).toBe(100);
    expect(contextLeftPercent(Number.NaN, 100_000)).toBe(100);
  });
});

describe("contextLeftTone", () => {
  it("≥50% bình thường, 20–49% cảnh báo, <20% nguy", () => {
    expect(contextLeftTone(100)).toBe("muted");
    expect(contextLeftTone(50)).toBe("muted");
    expect(contextLeftTone(49)).toBe("warn");
    expect(contextLeftTone(20)).toBe("warn");
    expect(contextLeftTone(19)).toBe("alert");
    expect(contextLeftTone(0)).toBe("alert");
  });
});
