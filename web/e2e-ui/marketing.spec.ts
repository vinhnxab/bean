import { expect, test } from "@playwright/test";

const BASE = "http://127.0.0.1:7878";
const PASSWORD = "084979274318";

test("marketing page loads without errors after login", async ({ page }) => {
  const consoleErrors: string[] = [];
  const pageErrors: string[] = [];
  const failedRequests: string[] = [];

  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });
  page.on("pageerror", (err) => pageErrors.push(err.message));
  page.on("requestfailed", (req) => failedRequests.push(req.url()));

  // 1. Đi tới login
  await page.goto(`${BASE}/login`);
  await page.waitForLoadState("networkidle");

  // 2. Điền mật khẩu vào input password đầu tiên
  const passwordInput = page.locator('input[type="password"]').first();
  await passwordInput.waitFor({ state: "visible" });
  await passwordInput.fill(PASSWORD);

  // 3. Submit form (nhấn Enter)
  await page.keyboard.press("Enter");
  await page.waitForLoadState("networkidle");

  // 4. Vào /marketing
  await page.goto(`${BASE}/marketing`);
  await page.waitForLoadState("networkidle");
  await page.waitForTimeout(2000); // cho các API fetch kịp phản hồi

  // 5. Chụp ảnh màn hình để bạn xem trực quan
  await page.screenshot({ path: "marketing-after-login.png", fullPage: true });

  // 6. In ra tất cả lỗi thu thập được
  console.log("\n=== CONSOLE ERRORS ===");
  console.log(consoleErrors.join("\n") || "(không có)");
  console.log("=== PAGE ERRORS ===");
  console.log(pageErrors.join("\n") || "(không có)");
  console.log("=== FAILED REQUESTS ===");
  console.log(failedRequests.join("\n") || "(không có)");

  // 7. Kiểm tra không có thông báo "something went wrong" trên trang
  const bodyText = await page.locator("body").textContent();
  expect(bodyText ?? "").not.toContain("something went wrong");
  expect(bodyText ?? "").not.toContain("đã xảy ra lỗi");
});
