#!/usr/bin/env node
/// Manual probe: real headless Chrome connects to a running bean-streamer
/// instance and reports WebRTC states to stdout. Usage:
///   node tests/fixtures/chrome_probe.mjs [url] [kill-after-ms]
/// With kill-after-ms the Chrome process is SIGKILLed mid-connection (tab
/// closed abruptly) to probe the server's zombie-session recovery.

import { spawn } from 'node:child_process';

const URL_TO_OPEN = process.argv[2] ?? 'http://127.0.0.1:8766/';
const KILL_AFTER_MS = Number(process.argv[3] ?? '0');
const CDP_PORT = 9223;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

const chrome = spawn(
  'google-chrome',
  [
    '--headless=new',
    '--no-sandbox',
    '--disable-gpu',
    `--remote-debugging-port=${CDP_PORT}`,
    `--user-data-dir=/tmp/chrome-probe-${process.pid}`,
    'about:blank',
  ],
  { stdio: 'ignore' },
);

try {
  let target;
  for (let i = 0; i < 50 && !target; i++) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${CDP_PORT}/json/list`)).json();
      target = list.find((t) => t.type === 'page');
    } catch {}
    if (!target) await wait(200);
  }
  if (!target) throw new Error('no CDP target');

  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = reject;
  });
  let nextId = 0;
  const pending = new Map();
  ws.onmessage = (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) {
      pending.get(msg.id)(msg);
      pending.delete(msg.id);
    }
  };
  const send = (method, params = {}) =>
    new Promise((resolve) => {
      const id = ++nextId;
      pending.set(id, resolve);
      ws.send(JSON.stringify({ id, method, params }));
    });

  await send('Page.enable');
  await send('Runtime.enable');
  await send('Page.navigate', { url: URL_TO_OPEN });
  await wait(1500);

  if (KILL_AFTER_MS > 0) {
    await send('Runtime.evaluate', { expression: `document.querySelector('#connect').click()` });
    await wait(KILL_AFTER_MS);
    console.log(new Date().toISOString(), 'SIGKILL chrome mid-connection');
    chrome.kill('SIGKILL');
    await wait(1000);
    process.exit(0);
  }

  await send('Runtime.evaluate', { expression: `document.querySelector('#connect').click()` });

  for (let i = 0; i < 40; i++) {
    await wait(1000);
    const st = await send('Runtime.evaluate', {
      expression:
        `document.querySelector('#status').textContent` +
        ` + ' | ice:' + (typeof peer !== 'undefined' && peer ? peer.iceConnectionState : '-')` +
        ` + ' | conn:' + (typeof peer !== 'undefined' && peer ? peer.connectionState : '-')`,
      returnByValue: true,
    });
    const line = st.result?.result?.value ?? '(no value)';
    console.log(new Date().toISOString(), line);
    if (/connected|closed|failed|Không/.test(line)) break;
  }
} finally {
  chrome.kill();
  process.exit(0);
}
