import { describe, expect, it } from "vitest";

import { groupByPlatform, isSocialPlatform, SOCIAL_PLATFORMS } from "./social";

/**
 * Helper thuần của sổ tài khoản (M37): danh sách nền tảng phải khớp server
 * (`SOCIAL_PLATFORMS` trong bean-types) và grouping giữ thứ tự list từ server.
 */
describe("marketing/social", () => {
  it("danh sách nền tảng khớp server (bean-types::rbac::SOCIAL_PLATFORMS)", () => {
    expect([...SOCIAL_PLATFORMS]).toEqual(["x", "facebook", "tiktok", "youtube"]);
  });

  it("isSocialPlatform nhận đúng, không phân biệt hoa/thường ở caller (server mới lowercase)", () => {
    expect(isSocialPlatform("x")).toBe(true);
    expect(isSocialPlatform("youtube")).toBe(true);
    expect(isSocialPlatform("discord")).toBe(false);
    expect(isSocialPlatform("")).toBe(false);
  });

  it("groupByPlatform gom nhóm và giữ thứ tự vào trước ra sau", () => {
    const grouped = groupByPlatform([
      { platform: "x", id: 1 },
      { platform: "facebook", id: 2 },
      { platform: "x", id: 3 },
    ]);
    expect(grouped).toEqual([
      {
        platform: "x",
        accounts: [
          { platform: "x", id: 1 },
          { platform: "x", id: 3 },
        ],
      },
      { platform: "facebook", accounts: [{ platform: "facebook", id: 2 }] },
    ]);
  });

  it("groupByPlatform rỗng khi danh sách rỗng", () => {
    expect(groupByPlatform([])).toEqual([]);
  });
});
