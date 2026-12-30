// Điều khiển Chrome (CDP 9222) thực hiện flow demo TikTok review trên Bean sandbox :8899.
// Dùng: node drive.js <scene>   (scene: 1|2|3|5|5b|6|7|8|9|10|11)
const { chromium } = require('/home/bean/dev/bean/web/node_modules/.pnpm/playwright-core@1.65.1/node_modules/playwright-core');
const fs = require('fs');
const sleep = ms => new Promise(r => setTimeout(r, ms));

const BASE = 'http://127.0.0.1:8899';
const PASS = process.env.DEMO_PASS || 'DemoReview2026!';

async function page() {
  const browser = await chromium.connectOverCDP('http://127.0.0.1:9222');
  const ctx = browser.contexts()[0];
  return ctx.pages()[0] || await ctx.newPage();
}

async typeSlow = null;
const typeSlow = async (locator, text) => {
  await locator.click();
  for (const ch of text) { await locator.type(ch, { delay: 50 + Math.random() * 50 }); }
};

async function login(p) {
  if (!p.url().includes('/login') && !(await p.locator('input[type=password]').count())) {
    await p.goto(BASE + '/login', { waitUntil: 'networkidle' });
  }
  await sleep(700);
  const passIn = p.locator('input[type=password]').first();
  await typeSlow(passIn, PASS);
  await sleep(400);
  await p.locator('button[type=submit]').first().click();
  await sleep(2500);
}

// scene 1: trang chủ
async function scene1(p) {
  await p.goto(BASE + '/', { waitUntil: 'networkidle' });
  await sleep(2200);
}

// scene 2: login → marketing
async function scene2(p) {
  await p.goto(BASE + '/login', { waitUntil: 'networkidle' });
  await sleep(800);
  await login(p);
  await sleep(600);
  await p.locator('a[href="/marketing"]').click();
  await sleep(2500);
}

// scene 3: Settings → Social accounts → bấm Kết nối TikTok → dialog OAuth hiện
async function scene3(p) {
  await p.goto(BASE + '/settings', { waitUntil: 'networkidle' });
  await sleep(1500);
  await p.locator('text=Social accounts').last().click();
  await sleep(1500);
  const row = p.locator('li').filter({ hasText: 'blackbean1909' }).filter({ hasText: /tiktok/i }).last();
  await row.scrollIntoViewIfNeeded();
  await sleep(600);
  await row.hover();
  await sleep(800);
  const connectBtn = row.locator('button[title*="onnect"], button[title*="ết nối"]').first();
  await connectBtn.click();
  await sleep(2500); // để reviewer thấy dialog OAuth với ô redirect URI
}

// scene 5: dialog OAuth đang mở → dán callback URL → bấm "Lấy liên kết ủy quyền"
// → hiện authorize URL (cảnh consent TikTok thật là scene 4, do người dùng tự làm)
async function scene5(p) {
  // đảm bảo dialog OAuth đang mở
  const dlg = p.locator('[role=dialog]');
  if (!(await dlg.count())) {
    await p.goto(BASE + '/settings', { waitUntil: 'networkidle' });
    await sleep(1500);
    await p.locator('text=Social accounts').last().click();
    await sleep(1500);
    const row = p.locator('li').filter({ hasText: 'blackbean1909' }).filter({ hasText: /tiktok/i }).last();
    await row.scrollIntoViewIfNeeded();
    await row.hover();
    await sleep(800);
    await row.locator('button[title*="onnect"], button[title*="ết nối"]').first().click();
    await sleep(1500);
  }
  const redirectIn = p.locator('#oauth-redirect');
  await typeSlow(redirectIn, 'https://blackbean.io.vn/callback');
  await sleep(600);
  await p.locator('button:has-text("Get authorization link"), button:has-text("authorization link")').first().click();
  await sleep(2000);
}

// scene 5b: dialog OAuth → dán callback URL thật → bấm Complete → "Đã kết nối"
async function scene5b(p) {
  const dlg = p.locator('[role=dialog]');
  if (!(await dlg.count())) {
    await p.goto(BASE + '/settings', { waitUntil: 'networkidle' });
    await sleep(1500);
    await p.locator('text=Social accounts').last().click();
    await sleep(1500);
    const row = p.locator('li').filter({ hasText: 'blackbean1909' }).filter({ hasText: /tiktok/i }).last();
    await row.scrollIntoViewIfNeeded();
    await row.hover();
    await sleep(800);
    await row.locator('button[title*="onnect"], button[title*="ết nối"]').first().click();
    await sleep(1500);
  }
  const cb = fs.readFileSync('/tmp/callback-url.txt', 'utf8').trim();
  const redirectIn = p.locator('#oauth-callback');
  await redirectIn.click();
  await redirectIn.fill('');
  await typeSlow(redirectIn, cb);
  await sleep(600);
  await p.locator('#oauth-password').fill(PASS);
  await sleep(400);
  await p.locator('button[type=submit]').last().click();
  await sleep(3000);
}

// scene 6: trang Marketing — xem hàng đợi bài draft
async function scene6(p) {
  await p.goto(BASE + '/marketing', { waitUntil: 'networkidle' });
  await sleep(2000);
  const row = p.locator('tbody tr').first();
  if (await row.count()) { await row.hover(); await sleep(1200); }
  await sleep(1000);
}

// scene 7: duyệt bài (step-up password) — chỉ mở dialog rồi huỷ để quay cảnh
async function scene7(p) {
  await p.goto(BASE + '/marketing', { waitUntil: 'networkidle' });
  await sleep(2000);
  const row = p.locator('tbody tr').first();
  await row.hover();
  await sleep(700);
  const approveBtn = row.locator('button[title="Approve"], button[title*="Duyệt"]').first();
  await approveBtn.click();
  await sleep(1800);
  await p.keyboard.press('Escape');
  await sleep(1200);
}

// scene 8 (M52): dialog "Tạo bài đăng" — UX TikTok bắt buộc cho review:
// chọn tài khoản tiktok → creator-info → file path → privacy (không default)
// → interaction → disclosure thương mại → preview + declaration
async function scene8(p) {
  // dọn state cũ: đóng mọi dialog còn mở từ lần chạy trước
  for (let i = 0; i < 3; i++) {
    if (await p.locator('[role=dialog]').count()) { await p.keyboard.press('Escape'); await sleep(500); }
  }
  await p.goto(BASE + '/login', { waitUntil: 'networkidle' });
  await sleep(800);
  await login(p);
  await p.goto(BASE + '/marketing', { waitUntil: 'networkidle' });
  await sleep(1500);
  await p.locator('button[aria-label="Create post"]').first().click();
  await sleep(1200);
  await p.locator('#create-post-account').selectOption({ label: 'Black Bean (tiktok)' });
  await sleep(2500); // chờ creator-info về (nickname hiện)
  await p.locator('#create-post-title').fill('Giới thiệu Bean — trợ lý AI cá nhân');
  await typeSlow(p.locator('#create-post-text'), 'Demo Content Posting API: Bean soạn và đăng video trực tiếp từ UI.');
  await sleep(600);
  await typeSlow(p.locator('#create-post-file'), 'tiktok-demo/sample-video.mp4');
  await sleep(600);
  // privacy: mở dropdown, chọn SELF_ONLY (sandbox chỉ có 3 mức; không default)
  await p.locator('#create-post-privacy').click();
  await sleep(700);
  await p.locator('#create-post-privacy').selectOption('SELF_ONLY');
  await sleep(800);
  // interaction: bật tắt bình luận để reviewer thấy cờ
  const comment = p.locator('[role=dialog] input[type=checkbox]').nth(0);
  await comment.check();
  await sleep(300);
  await comment.uncheck();
  await sleep(600);
  // disclosure thương mại: bật toggle → radio "Thương hiệu của bạn"
  const brand = p.locator('[role=dialog] fieldset').filter({ hasText: /Commercial/i }).locator('input[type=checkbox]').first();
  await brand.check();
  await sleep(800);
  // cuộn xuống preview + declaration, dừng khung hình
  await p.locator('#create-post-scheduled').scrollIntoViewIfNeeded();
  await sleep(1500);
  const dialogBox = await p.locator('[role=dialog]').boundingBox();
  if (dialogBox) await p.mouse.wheel(0, 400);
  await sleep(2000);
}

// scene 9: soạn bài TikTok thật → tạo draft (hẹn ~2.5 phút tới)
async function scene9(p) {
  // dọn state cũ
  for (let i = 0; i < 3; i++) {
    if (await p.locator('[role=dialog]').count()) { await p.keyboard.press('Escape'); await sleep(500); }
  }
  await p.goto(BASE + '/login', { waitUntil: 'networkidle' });
  await sleep(700);
  await login(p);
  await p.goto(BASE + '/marketing', { waitUntil: 'networkidle' });
  await sleep(1500);
  await p.locator('button[aria-label="Create post"]').first().click();
  await sleep(1200);
  await p.locator('#create-post-account').selectOption({ label: 'Black Bean (tiktok)' });
  await sleep(2500);
  await p.locator('#create-post-title').fill('Meet Bean — personal AI assistant');
  await p.locator('#create-post-text').fill('Bean drafts, schedules and posts videos for you — straight from its own UI. #Bean #AI #Automation');
  await sleep(500);
  await p.locator('#create-post-file').fill('tiktok-demo/sample-video.mp4');
  await sleep(500);
  await p.locator('#create-post-privacy').click();
  await sleep(600);
  await p.locator('#create-post-privacy').selectOption('SELF_ONLY');
  await sleep(600);
  const d = new Date(Date.now() + 150 * 1000);
  const pad = n => String(n).padStart(2, '0');
  await p.locator('#create-post-scheduled').fill(`${d.getFullYear()}-${pad(d.getMonth()+1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`);
  await sleep(400);
  await p.locator('[role=dialog] input[type=password]').fill(PASS);
  await sleep(400);
  await p.locator('[role=dialog] button[type=submit]').last().click();
  await sleep(3000);
}

// scene 10: duyệt bài (step-up) + chờ worker đăng thật
async function scene10(p) {
  // dọn state cũ
  for (let i = 0; i < 3; i++) {
    if (await p.locator('[role=dialog]').count()) { await p.keyboard.press('Escape'); await sleep(500); }
  }
  await p.goto(BASE + '/marketing', { waitUntil: 'networkidle' });
  await sleep(1500);
  await login(p).catch(() => {});
  const row = p.locator('tbody tr').filter({ hasText: /Meet Bean/i }).first();
  await row.waitFor({ timeout: 15000 });
  await row.hover();
  await sleep(900);
  await row.locator('button[aria-label="Approve"]').click();
  await sleep(1200);
  const dlg = p.locator('[role=dialog]').last();
  await dlg.locator('input[type=password]').fill(PASS);
  await sleep(400);
  await dlg.locator('button[type=submit]').last().click();
  await sleep(2500);
  console.log('đã duyệt — chờ worker đăng (scheduled_at tới hạn + worker tick 30s)…');
  for (let i = 0; i < 22; i++) {
    await sleep(5000);
    const status = await row.innerText().catch(() => '');
    if (/posted|published|failed/i.test(status)) {
      console.log('trạng thái cuối:', status.replace(/\s+/g, ' ').slice(0, 120));
      break;
    }
    if (i === 21) console.log('hết giờ chờ — trạng thái hiện tại:', status.replace(/\s+/g, ' ').slice(0, 120));
  }
  await sleep(1500);
}

// scene 11: hiển thị hàng đợi với status "Published"
async function scene11(p) {
  await p.goto(BASE + '/marketing', { waitUntil: 'networkidle' });
  await sleep(1500);
  await login(p).catch(() => {});
  const row = p.locator('tbody tr').filter({ hasText: /Meet Bean/i }).first();
  await row.waitFor({ timeout: 15000 });
  await row.hover();
  await sleep(900);
  await row.scrollIntoViewIfNeeded();
  await sleep(6000);
}

(async () => {
  const scene = process.argv[2] || '1';
  const fn = { 1: scene1, 2: scene2, 3: scene3, 5: scene5, '5b': scene5b, 6: scene6, 7: scene7, 8: scene8, 9: scene9, 10: scene10, 11: scene11 }[scene];
  if (!fn) { console.error('scene không hợp lệ:', scene); process.exit(1); }
  const { main } = await page();
  await main.setViewportSize({ width: 1920, height: 1040 });
  await main.bringToFront();
  await fn(main);
  console.log('scene', scene, 'xong');
  process.exit(0);
})().catch(e => { console.error('LỖI scene', process.argv[2], ':', e.message); process.exit(1); });
