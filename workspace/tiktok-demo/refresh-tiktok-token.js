// Làm mới access token TikTok từ refresh token trong secrets.env, ghi lại ATOMIC vào
// cả ~/.bean-demo/secrets.env (demo) và ~/.bean/secrets.env (production).
// KHÔNG bao giờ in giá trị token ra stdout — chỉ in trạng thái.
// Dùng: node workspace/tiktok-demo/refresh-tiktok-token.js
const fs = require('fs');

const FILES = ['/home/bean/.bean-demo/secrets.env', '/home/bean/.bean/secrets.env'];
const SLOT = 'BEAN_SOCIAL_TIKTOK_BFDED282';

function parseEnv(text) {
  const map = new Map();
  for (const line of text.split('\n')) {
    const m = line.match(/^([A-Z_0-9]+)=(.*)$/);
    if (m) map.set(m[1], m[2]);
  }
  return map;
}

(async () => {
  const raw = fs.readFileSync(FILES[0], 'utf8');
  const env = parseEnv(raw);
  const clientKey = env.get(`${SLOT}_CLIENT_ID`);
  const clientSecret = env.get(`${SLOT}_CLIENT_SECRET`);
  const refreshToken = env.get(`${SLOT}_REFRESH`);
  if (!clientKey || !clientSecret || !refreshToken) {
    console.error('THIẾU slot:', ['CLIENT_ID', 'CLIENT_SECRET', 'REFRESH'].filter(s => !env.get(`${SLOT}_${s}`)).join(', '));
    process.exit(1);
  }
  const body = new URLSearchParams({
    client_key: clientKey,
    client_secret: clientSecret,
    grant_type: 'refresh_token',
    refresh_token: refreshToken,
  });
  const res = await fetch('https://open.tiktokapis.com/v2/oauth/token/', {
    method: 'POST',
    headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
    body: body.toString(),
  });
  const data = await res.json();
  if (!data.access_token) {
    console.error('REFRESH THẤT BẠI:', res.status, JSON.stringify({ error: data.error, error_description: data.error_description, code: data.code }));
    process.exit(1);
  }
  const updates = new Map([[`${SLOT}_TOKEN`, data.access_token]]);
  if (data.refresh_token) updates.set(`${SLOT}_REFRESH`, data.refresh_token);
  for (const file of FILES) {
    let text = fs.readFileSync(file, 'utf8');
    for (const [key, value] of updates) {
      const re = new RegExp(`^${key}=.*$`, 'm');
      if (re.test(text)) text = text.replace(re, `${key}=${value}`);
      else text += `\n${key}=${value}\n`;
    }
    const tmp = `${file}.tmp`;
    fs.writeFileSync(tmp, text, { mode: 0o600 });
    fs.renameSync(tmp, file);
  }
  console.log('REFRESH OK — expires_in:', data.expires_in, 'giây; refresh token luân phiên:', data.refresh_token ? 'có' : 'không');
})().catch(e => { console.error('ERR', e.message); process.exit(1); });
