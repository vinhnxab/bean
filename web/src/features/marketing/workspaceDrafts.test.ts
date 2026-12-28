import { describe, expect, it } from "vitest";

import { formatDraftSize } from "./WorkspaceDrafts";

/**
 * Helper thuần của panel nháp marketing (M24/M48): nháp thường nhỏ nên dưới
 * 1 KB hiển thị đúng số byte, từ 1 KB trở lên làm tròn 1 chữ số thập phân.
 */
describe("marketing/formatDraftSize", () => {
  it("dưới 1 KB hiển thị đúng số byte", () => {
    expect(formatDraftSize(0)).toBe("0 B");
    expect(formatDraftSize(1)).toBe("1 B");
    expect(formatDraftSize(1023)).toBe("1023 B");
  });

  it("từ 1 KB trở lên hiển thị KB với 1 chữ số thập phân", () => {
    expect(formatDraftSize(1024)).toBe("1.0 KB");
    expect(formatDraftSize(1536)).toBe("1.5 KB");
    expect(formatDraftSize(2048)).toBe("2.0 KB");
  });
});
