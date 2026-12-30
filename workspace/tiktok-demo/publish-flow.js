// Luồng đăng thật lên TikTok sandbox với UI M52, quay thành 2 cảnh:
//   node publish-flow.js create   → scene 9 : dialog "Create post" (UX TikTok) + tạo draft
//   node publish-flow.js approve  → scene 10: duyệt (step-up) + chờ worker đăng → status "Posted"
// Token TikTok sandbox phải còn hạn — chạy lại refresh-tiktok-token.js nếu hết.
const { chromium } = require('/home/bean/dev/bean/web/node_modules/.pnpm/playwright-core@1.65.1/node_modules/playwright-core');
const sleep = ms => new Promise(r => setTimeout(r, ms));

const BASE = 'http://127.0.0.1:8899';
const PASS = process.env.DEMO_PASS || 'DemoReview2026!';
const FILE = 'tiktok-demo/sample-video.mp4';

async function page() {
  const browser = await chromium.connectOverCDP('http://127.0.0.1:9222');
  const ctx = browser.contexts()[0];
  return { main: ctx.pages().find(p => p.url().includes('8899')) || await ctx.newPage(), ctx };
}

async function login(p) {
  if (p.url().includes('/login') || await p.locator('input[type=password]').count()) {
    await p.goto(BASE + '/login', { waitUntil: 'networkidle' });
    await sleep(600);
    await p.locator('input[type=password]').first().fill(PASS);
    await p.locator('button[type=submit]').first().click();
    await sleep(2500);
  }
}

function localDatetimePlus(seconds) {
  const d = new Date(Date.now() + seconds * 1000);
  const pad = n => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

async function cleanDialogs(p) {
  for (let i = 0; i < 3; i++) {
    if (await p.locator('[role=dialog]').count()) { await p.keyboard.press('Escape'); await sleep(500); }
  }
}

// ---------- scene 9: soạn bài + tạo draft ----------
async function create(p) {
  await cleanDialogs(p);
  await p.goto(BASE + '/login', { waitUntil: 'networkidle' });
  await sleep(700);
  await login(p);
  await p.goto(BASE + '/marketing', { waitUntil: 'networkidle' });
  await sleep(1500);
  await p.locator('button[aria-label="Create post"]').first().click();
  await sleep(1200);
  await p.locator('#create-post-account').selectOption({ label: 'Black Bean (tiktok)' });
  await sleep(2500); // creator-info
  await p.locator('#create-post-title').fill('Meet Bean — personal AI assistant');
  await p.locator('#create-post-text').fill('Bean drafts, schedules and posts videos for you — straight from its own UI. #Bean #AI #Automation');
  await sleep(500);
  await p.locator('#create-post-file').fill(FILE);
  await sleep(500);
  await p.locator('#create-post-privacy').click();
  await sleep(600);
  await p.locator('#create-post-privacy').selectOption('SELF_ONLY');
  await sleep(600);
  // hẹn ~2.5 phút tới để worker đăng ngay sau khi duyệt
  await p.locator('#create-post-scheduled').fill(localDatetimePlus(150));
  await sleep(400);
  await p.locator('[role=dialog] input[type=password]').fill(PASS);
  await sleep(400);
  await p.locator('[role=dialog] button[type=submit]').last().click();
  await sleep(3000);
  console.log('scene 9 xong — bài đã vào hàng đợi ở trạng thái Draft');
}

// ---------- scene 10: duyệt + chờ đăng ----------
async function approve(p) {
  await cleanDialogs(p);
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
  // chờ status chuyển sang published/processing, tối đa ~110s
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

(async () => {
  const phase = process.argv[2];
  const { main } = await page();
  await main.setViewportSize({ width: 1920, height: 1040 });
  await main.bringToFront();
  if (phase === 'create') await create(main);
  else if (phase === 'approve') await approve(main);
  else { console.error('pha không hợp lệ: create | approve'); process.exit(1); }
  process.exit(0);
})().catch(e => { console.error('LỖI', process.argv[2], ':', e.message); process.exit(1); });
