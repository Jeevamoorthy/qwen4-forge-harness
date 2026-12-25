import { chromium } from 'playwright-core';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { randomUUID } from 'node:crypto';
import { renderResumeHtml } from './resume_templates.mjs';

const profile = process.argv[2];
let liveBrowser = null;
let livePage = null;
let lastOpened = '';
let lastDestination = '';
let streamServer = null;
let screencastCdp = null;
let screencastPage = null;
let screencastActive = false;
let latestFrame = null;
const streamClients = new Set();

const sleep = ms => new Promise(r => setTimeout(r, ms));
const jitter = (min = 40, max = 140) => sleep(Math.round(min + Math.random() * (max - min)));

const OVERLAY_SCRIPT = `(() => {
  if (window.__forgeOverlayInstalled || window !== window.top) return;
  window.__forgeOverlayInstalled = true;
  const mount = () => {
    if (!document.documentElement || document.getElementById('__forge-agent-frame')) return;
    const style = document.createElement('style');
    style.textContent = \`
      @keyframes __forgePulse { 0%,100% { opacity:1; transform:scale(1); } 50% { opacity:.45; transform:scale(.85); } }
      @keyframes __forgeRipple { 0% { opacity:.85; transform:translate(-50%,-50%) scale(.2); } 100% { opacity:0; transform:translate(-50%,-50%) scale(2.2); } }
      #__forge-agent-frame { position:fixed; inset:0; pointer-events:none; z-index:2147483645;
        box-shadow:inset 0 0 0 2px rgba(34,197,94,.75), inset 0 0 14px rgba(34,197,94,.18); }
      #__forge-agent-pill { position:fixed; right:12px; bottom:12px; pointer-events:none; z-index:2147483647;
        display:flex; align-items:center; gap:6px; padding:4px 10px; border-radius:999px;
        background:rgba(15,23,42,.88); color:#dcfce7; border:1px solid rgba(34,197,94,.7);
        font:600 11px/1 system-ui,-apple-system,sans-serif; letter-spacing:.03em;
        box-shadow:0 2px 10px rgba(0,0,0,.28); }
      #__forge-agent-dot { width:7px; height:7px; border-radius:50%; background:#22c55e;
        animation:__forgePulse 1.4s ease-in-out infinite; }
      #__forge-cursor { position:fixed; width:12px; height:12px; border-radius:50%; pointer-events:none;
        z-index:2147483646; background:#22c55e; border:2px solid #fff; box-shadow:0 1px 6px rgba(0,0,0,.4);
        transform:translate(-50%,-50%); transition:left 120ms cubic-bezier(.2,.8,.2,1), top 120ms cubic-bezier(.2,.8,.2,1), opacity 180ms; opacity:0; }
      .__forge-ripple { position:fixed; width:26px; height:26px; border-radius:50%; pointer-events:none;
        z-index:2147483646; border:2px solid #22c55e; animation:__forgeRipple 420ms ease-out forwards; }
    \`;
    document.documentElement.appendChild(style);
    const frame = document.createElement('div');
    frame.id = '__forge-agent-frame';
    const pill = document.createElement('div');
    pill.id = '__forge-agent-pill';
    pill.innerHTML = '<span id="__forge-agent-dot"></span><span id="__forge-agent-label">LIVE</span>';
    const cursor = document.createElement('div');
    cursor.id = '__forge-cursor';
    document.documentElement.appendChild(frame);
    document.documentElement.appendChild(pill);
    document.documentElement.appendChild(cursor);
  };
  window.__forgeOverlay = (state) => {
    mount();
    const label = document.getElementById('__forge-agent-label');
    const cursor = document.getElementById('__forge-cursor');
    if (label && state?.label) label.textContent = String(state.label).slice(0, 42);
    if (cursor && Number.isFinite(state?.x) && Number.isFinite(state?.y)) {
      cursor.style.left = state.x + 'px';
      cursor.style.top = state.y + 'px';
      cursor.style.opacity = '1';
      if (state.click) {
        const rip = document.createElement('div');
        rip.className = '__forge-ripple';
        rip.style.left = state.x + 'px';
        rip.style.top = state.y + 'px';
        document.documentElement.appendChild(rip);
        setTimeout(() => rip.remove(), 450);
      }
    }
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', mount, { once: true });
  else mount();
})();`;

function broadcast(payload) {
  const chunk = `data: ${JSON.stringify(payload)}\n\n`;
  for (const res of streamClients) {
    try { res.write(chunk); } catch { streamClients.delete(res); }
  }
}

async function stopScreencast() {
  if (screencastCdp && screencastActive) {
    await screencastCdp.send('Page.stopScreencast').catch(() => {});
  }
  if (screencastCdp) {
    await screencastCdp.detach().catch(() => {});
  }
  screencastCdp = null;
  screencastPage = null;
  screencastActive = false;
}

async function ensureScreencast(context, page) {
  if (!page || page.isClosed() || streamClients.size === 0) return;
  if (screencastActive && screencastPage === page && screencastCdp) return;
  await stopScreencast();
  try {
    const cdp = await context.newCDPSession(page);
    screencastCdp = cdp;
    screencastPage = page;
    screencastActive = true;
    cdp.on('Page.screencastFrame', async ({ data, metadata, sessionId }) => {
      cdp.send('Page.screencastFrameAck', { sessionId }).catch(() => {});
      const frame = {
        type: 'frame',
        image: data,
        url: page.url(),
        ts: metadata?.timestamp || Date.now() / 1000,
        viewport: page.viewportSize(),
      };
      latestFrame = frame;
      broadcast(frame);
    });
    const vp = page.viewportSize() || { width: 1100, height: 780 };
    await cdp.send('Page.startScreencast', {
      format: 'jpeg',
      quality: 68,
      maxWidth: Math.min(1400, vp.width),
      maxHeight: Math.min(1000, vp.height),
      everyNthFrame: 1,
    });
  } catch {
    screencastActive = false;
  }
}

function ensureStreamServer() {
  if (streamServer || !profile) return;
  try {
    mkdirSync(profile, { recursive: true });
    streamServer = createServer((req, res) => {
      if (req.url === '/stream') {
        res.writeHead(200, {
          'Content-Type': 'text/event-stream; charset=utf-8',
          'Cache-Control': 'no-cache, no-transform',
          'Connection': 'keep-alive',
          'Access-Control-Allow-Origin': '*',
        });
        res.write(': connected\n\n');
        streamClients.add(res);
        if (latestFrame) {
          res.write(`data: ${JSON.stringify(latestFrame)}\n\n`);
        }
        if (liveBrowser?.isConnected() && livePage && !livePage.isClosed()) {
          const ctx = liveBrowser.contexts()[0];
          if (ctx) void ensureScreencast(ctx, livePage);
        }
        const ping = setInterval(() => {
          try { res.write(': ping\n\n'); } catch { clearInterval(ping); streamClients.delete(res); }
        }, 12000);
        req.on('close', () => {
          clearInterval(ping);
          streamClients.delete(res);
          if (streamClients.size === 0) void stopScreencast();
        });
      } else if (req.url === '/health') {
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ ok: true, clients: streamClients.size, streaming: screencastActive }));
      } else {
        res.writeHead(404);
        res.end();
      }
    });
    streamServer.listen(0, '127.0.0.1', () => {
      const addr = streamServer.address();
      if (addr && typeof addr === 'object') {
        writeFileSync(join(profile, 'forge-stream.json'), JSON.stringify({ port: addr.port }));
      }
    });
    streamServer.unref();
  } catch {
    streamServer = null;
  }
}

async function setOverlay(page, state) {
  try {
    await page.evaluate(OVERLAY_SCRIPT);
    await page.evaluate(s => window.__forgeOverlay?.(s), state);
  } catch {}
}

async function pageState(page) {
  try {
    return await page.evaluate(() => {
      const visible = e => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(e).visibility !== 'hidden'; };
      const text = (document.body?.innerText || '').trim();
      const busy = [...document.querySelectorAll('[aria-busy="true"],[role="progressbar"],[aria-label="Loading"]')].some(visible);
      const jobs = [...document.querySelectorAll('a[href*="/jobs/"]')].some(e => visible(e) && /\/jobs\/[^/?#]+/.test(e.getAttribute('href') || ''));
      const jobSearch = /(^|\.)wellfound\.com$/i.test(location.hostname) && /^\/jobs\/?$/.test(location.pathname);
      if (document.readyState === 'loading' || busy || (jobSearch && !jobs && text.length < 500)) return 'loading';
      if (/verify you are human|access denied|checking your browser/i.test(text.slice(0, 1500))) return 'blocked';
      return 'ready';
    });
  } catch { return 'loading'; }
}

function urlOf(raw) {
  const u = new URL(raw);
  if (!['http:', 'https:'].includes(u.protocol) || u.username || u.password)
    throw new Error('Use an HTTP(S) address without credentials.');
  return u.href;
}

async function connect() {
  try {
    const [port, path] = readFileSync(join(profile, 'DevToolsActivePort'), 'utf8').trim().split(/\r?\n/);
    if (!/^\d+$/.test(port) || !path?.startsWith('/devtools/browser/')) return null;
    return await chromium.connectOverCDP('ws://127.0.0.1:' + port + path, { timeout: 1200 });
  } catch { return null; }
}

async function targetId(context, page) {
  const cdp = await context.newCDPSession(page);
  try { return (await cdp.send('Target.getTargetInfo')).targetInfo.targetId; }
  finally { await cdp.detach(); }
}

async function select(context, page) {
  writeFileSync(join(profile, 'forge-active-page.txt'), await targetId(context, page));
}

async function current(context) {
  try {
    const id = readFileSync(join(profile, 'forge-active-page.txt'), 'utf8').trim();
    for (const page of context.pages())
      if (!page.isClosed() && await targetId(context, page) === id) return page;
  } catch {}
  return null;
}

async function launch() {
  const bases = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles, process.env.LOCALAPPDATA].filter(Boolean);
  const exe = bases.flatMap(b => [join(b, 'Microsoft', 'Edge', 'Application', 'msedge.exe'),
    join(b, 'Google', 'Chrome', 'Application', 'chrome.exe')]).find(existsSync);
  if (!exe) throw new Error('Install Edge or Chrome to use the in-app browser.');
  mkdirSync(profile, { recursive: true });
  const child = spawn(exe, ['--headless=new', '--remote-debugging-port=0', '--user-data-dir=' + profile,
    '--no-first-run', '--no-default-browser-check', '--disable-background-networking', 'about:blank'],
    { detached: true, stdio: 'ignore', windowsHide: true });
  let failure;
  child.on('error', e => { failure = e; });
  child.unref();
  for (let i = 0; i < 60; i++) {
    if (failure) throw failure;
    const browser = await connect();
    if (browser) return browser;
    await sleep(250);
  }
  throw new Error('The in-app browser failed to start.');
}

async function renderPdf(context, input) {
  const html = input.html || renderResumeHtml(input.profile || {}, input.template || 'classic_ats', { onePage: input.onePage !== false });
  const outputPath = String(input.outputPath || '').trim();
  if (!outputPath) throw new Error('Missing PDF outputPath.');
  mkdirSync(dirname(outputPath), { recursive: true });
  const pdfPage = await context.newPage();
  try {
    await pdfPage.setContent(html, { waitUntil: 'load', timeout: 15000 });
    const bytes = await pdfPage.pdf({
      path: outputPath,
      format: input.format || 'A4',
      printBackground: true,
      preferCSSPageSize: true,
    });
    const heightPx = await pdfPage.evaluate(() => document.documentElement.scrollHeight);
    const pagesEstimate = Math.max(1, Math.ceil(heightPx / 1080));
    return { pdf_path: outputPath, bytes: bytes.length, pages_estimate: pagesEstimate };
  } finally {
    await pdfPage.close().catch(() => {});
  }
}

async function main(input) {
  if (!profile) throw new Error('Missing browser profile.');
  let browser = liveBrowser?.isConnected() ? liveBrowser : await connect();
  if (!browser && ['open', 'render_pdf'].includes(input.action)) browser = await launch();
  if (!browser) throw new Error('Open a website in the browser pane first.');
  liveBrowser = browser;

  if (input.action === 'close') {
    await stopScreencast();
    if (streamServer) { streamServer.close(); streamServer = null; }
    const cdp = await browser.newBrowserCDPSession();
    await cdp.send('Browser.close').catch(() => {});
    await browser.close().catch(() => {});
    liveBrowser = null; livePage = null;
    return { closed: true };
  }

  const context = browser.contexts()[0];
  if (!context) throw new Error('Browser context unavailable.');

  if (input.action === 'render_pdf') {
    return await renderPdf(context, input);
  }

  let page = livePage && !livePage.isClosed() ? livePage : await current(context);
  if (!page && input.action !== 'open') throw new Error('The browser tab is no longer available.');
  if (!page) {
    page = await context.newPage();
    await page.addInitScript(OVERLAY_SCRIPT).catch(() => {});
  }
  livePage = page;

  let viewport = { width: 1100, height: 780 };
  try {
    const saved = JSON.parse(readFileSync(join(profile, 'forge-viewport.json'), 'utf8'));
    if (Number.isInteger(saved.width) && Number.isInteger(saved.height) && saved.width >= 320 && saved.width <= 2000 && saved.height >= 240 && saved.height <= 1600) viewport = saved;
  } catch {}
  const actual = page.viewportSize();
  if (!actual || actual.width !== viewport.width || actual.height !== viewport.height)
    await page.setViewportSize(viewport);

  if (input.action === 'open') {
    const url = urlOf(input.url);
    if (!(input.reuse && ((lastOpened === url && lastDestination === page.url()) || page.url() === url))) {
      await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 25000 });
      lastOpened = url;
      lastDestination = page.url();
    }
    await select(context, page);
    await setOverlay(page, { label: 'LIVE' });
    await ensureScreencast(context, page);
  } else if (input.action === 'resize') {
    const width = Math.max(320, Math.min(2000, Math.round(Number(input.width) || 1100)));
    const height = Math.max(240, Math.min(1600, Math.round(Number(input.height) || 780)));
    await page.setViewportSize({ width, height });
    writeFileSync(join(profile, 'forge-viewport.json'), JSON.stringify({ width, height }));
    if (screencastActive) { await stopScreencast(); await ensureScreencast(context, page); }
  } else if (input.action === 'overlay') {
    await setOverlay(page, { label: input.label || 'LIVE', x: input.x, y: input.y, click: Boolean(input.click) });
  } else if (input.action === 'point') {
    const px = Number(input.x), py = Number(input.y);
    await setOverlay(page, { label: input.label || 'CLICK', x: px, y: py, click: true });
    await page.mouse.click(px, py);
  } else if (input.action === 'move') {
    const px = Number(input.x), py = Number(input.y);
    await setOverlay(page, { x: px, y: py });
    await page.mouse.move(px, py);
  } else if (input.action === 'drag') {
    await page.mouse.move(Number(input.x), Number(input.y));
    await page.mouse.down();
    try { await page.mouse.move(Number(input.endX), Number(input.endY), { steps: 8 }); }
    finally { await page.mouse.up(); }
  } else if (input.action === 'type') {
    await setOverlay(page, { label: 'TYPING' });
    await page.keyboard.insertText(String(input.text ?? '').slice(0, 10000));
  } else if (input.action === 'fill') {
    if (!/^(?:forge|f)-[a-f0-9-]+$/.test(input.ref ?? '')) throw new Error('Invalid element reference.');
    const loc = page.locator('[data-forge-ref="' + input.ref + '"]');
    await loc.scrollIntoViewIfNeeded({ timeout: 5000 }).catch(() => {});
    const box = await loc.boundingBox().catch(() => null);
    if (box) await setOverlay(page, { label: 'FILLING', x: box.x + box.width / 2, y: box.y + box.height / 2, click: true });
    await jitter(35, 110);
    if (input.clear === false) {
      await loc.click({ timeout: 8000 });
      await page.keyboard.insertText(String(input.text ?? '').slice(0, 10000));
    } else {
      await loc.fill(String(input.text ?? '').slice(0, 10000), { timeout: 8000 });
    }
  } else if (input.action === 'fill_batch') {
    const items = Array.isArray(input.fields) ? input.fields.slice(0, 25) : [];
    const filled = [];
    for (const f of items) {
      if (!/^(?:forge|f)-[a-f0-9-]+$/.test(f?.ref ?? '')) continue;
      const loc = page.locator('[data-forge-ref="' + f.ref + '"]');
      await loc.scrollIntoViewIfNeeded({ timeout: 4000 }).catch(() => {});
      const box = await loc.boundingBox().catch(() => null);
      if (box) await setOverlay(page, { label: `FILLING ${filled.length + 1}/${items.length}`, x: box.x + box.width / 2, y: box.y + box.height / 2, click: true });
      await jitter(45, 130);
      await loc.fill(String(f.text ?? '').slice(0, 10000), { timeout: 8000 });
      filled.push(f.ref);
    }
    return { url: page.url(), title: await page.title(), viewport: page.viewportSize(), status: await pageState(page), filled };
  } else if (input.action === 'select') {
    if (!/^(?:forge|f)-[a-f0-9-]+$/.test(input.ref ?? '')) throw new Error('Invalid element reference.');
    const loc = page.locator('[data-forge-ref="' + input.ref + '"]');
    await loc.scrollIntoViewIfNeeded({ timeout: 5000 }).catch(() => {});
    const val = String(input.value ?? '');
    await loc.selectOption([{ value: val }, { label: val }], { timeout: 8000 }).catch(() => loc.selectOption(val, { timeout: 8000 }));
  } else if (input.action === 'key') {
    if (!['Enter', 'Tab', 'Shift+Tab', 'Backspace', 'Delete', 'Escape', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Control+A'].includes(input.key))
      throw new Error('Unsupported key.');
    await page.keyboard.press(input.key);
  } else if (input.action === 'scroll') {
    const sx = Number.isFinite(Number(input.x)) ? Number(input.x) : viewport.width / 2;
    const sy = Number.isFinite(Number(input.y)) ? Number(input.y) : viewport.height / 2;
    await page.mouse.move(sx, sy);
    await page.mouse.wheel(0, Math.max(-3000, Math.min(3000, Number(input.delta) || 0)));
  } else if (input.action === 'back') {
    await page.goBack({ waitUntil: 'domcontentloaded', timeout: 15000 });
  } else if (input.action === 'forward') {
    await page.goForward({ waitUntil: 'domcontentloaded', timeout: 15000 });
  } else if (input.action === 'reload') {
    await page.reload({ waitUntil: 'domcontentloaded', timeout: 15000 });
  } else if (!['frame', 'read', 'click', 'screenshot'].includes(input.action)) {
    throw new Error('Unsupported browser action.');
  }

  if (input.action === 'click') {
    if (!/^(?:forge|f)-[a-f0-9-]+$/.test(input.ref ?? '')) throw new Error('Invalid element reference.');
    const loc = page.locator('[data-forge-ref="' + input.ref + '"]');
    await loc.scrollIntoViewIfNeeded({ timeout: 5000 }).catch(() => {});
    const box = await loc.boundingBox().catch(() => null);
    if (box) await setOverlay(page, { label: 'CLICKING', x: box.x + box.width / 2, y: box.y + box.height / 2, click: true });
    await jitter(35, 110);
    await loc.click({ timeout: 10000 });
  }

  const popup = context.pages().filter(p => !p.isClosed()).at(-1);
  if (popup && popup !== page && popup.opener && await popup.opener() === page) {
    page = popup; livePage = page; await select(context, page);
    await ensureScreencast(context, page);
  }
  if (streamClients.size > 0 && !screencastActive) await ensureScreencast(context, page);
  if (['point', 'drag', 'scroll', 'key', 'type', 'fill', 'select'].includes(input.action)) await page.waitForTimeout(25);

  const meta = await page.evaluate(() => {
    const el = document.activeElement;
    const focus = el?.matches('input,textarea,[contenteditable=true]') ? (el.getAttribute('type') === 'password' ? 'password' : 'text') : null;
    return { focus };
  });

  let details = meta;
  if (input.action === 'scroll') {
    details = await page.evaluate(() => ({
      scrollY: Math.round(window.scrollY),
      scrollHeight: document.documentElement.scrollHeight,
      viewportHeight: window.innerHeight,
    }));
  }

  // Lean modal-first DOM reader to keep OCC-4B / Qwen4 well inside context limits.
  if (input.action === 'read') {
    const maxChars = Math.max(800, Math.min(6000, Number(input.maxChars) || 2600));
    const maxEls = Math.max(15, Math.min(65, Number(input.maxElements) || 40));
    details = await page.evaluate(({ seed, maxChars, maxEls }) => {
      document.querySelectorAll('[data-forge-ref]').forEach(e => e.removeAttribute('data-forge-ref'));
      const sel = 'a[href],button,input:not([type=password]),textarea,select,[role="button"],[role="link"]';
      const dialogs = [...document.querySelectorAll('[role="dialog"],[aria-modal="true"]')].filter(d => {
        const r = d.getBoundingClientRect();
        const st = getComputedStyle(d);
        return r.width > 120 && r.height > 80 && st.visibility !== 'hidden' && st.display !== 'none';
      });
      const activeModal = dialogs.at(-1) || null;
      const collect = (root, out, seen, max) => {
        for (const item of root.querySelectorAll(sel)) {
          if (out.length >= max) break;
          if (seen.has(item)) continue;
          const r = item.getBoundingClientRect();
          if (!r.width || !r.height || getComputedStyle(item).visibility === 'hidden') continue;
          const tag = item.tagName.toLowerCase();
          const label = (item.innerText || item.getAttribute('aria-label') || item.getAttribute('placeholder') || item.getAttribute('title') || '').replace(/\s+/g, ' ').trim().slice(0, 90);
          const href = tag === 'a' ? item.href : undefined;
          if (!label && !href && tag !== 'input' && tag !== 'textarea' && tag !== 'select') continue;
          seen.add(item);
          const ref = 'f-' + seed + '-' + out.length;
          item.setAttribute('data-forge-ref', ref);
          const entry = { ref, tag };
          const type = item.getAttribute('type');
          const name = item.getAttribute('name');
          if (type) entry.type = type;
          if (name) entry.name = name;
          if (label) entry.label = label;
          if (href) entry.href = href.slice(0, 140);
          if (tag === 'input' || tag === 'textarea' || tag === 'select') entry.value_present = Boolean(item.value);
          out.push(entry);
        }
      };
      const elements = [];
      const seen = new Set();
      if (activeModal) collect(activeModal, elements, seen, maxEls);
      if (elements.length < maxEls) collect(document, elements, seen, maxEls);
      const modalText = activeModal ? (activeModal.innerText || '').trim().slice(0, Math.round(maxChars * 0.75)) : '';
      const pageText = (document.body?.innerText || '').replace(/\n{3,}/g, '\n\n').slice(0, activeModal ? Math.round(maxChars * 0.35) : maxChars);
      const text = activeModal ? ('[OPEN MODAL]\n' + modalText + '\n\n[BACKGROUND]\n' + pageText) : pageText;
      return {
        text,
        in_modal: Boolean(activeModal),
        elements,
        scrollY: Math.round(window.scrollY),
        scrollHeight: document.documentElement.scrollHeight,
        viewportHeight: window.innerHeight,
      };
    }, { seed: randomUUID().slice(0, 6), maxChars, maxEls });
  }

  const quality = ['scroll', 'drag', 'move'].includes(input.action) ? 60 : (input.action === 'screenshot' ? 82 : 70);
  const needImage = input.noFrame ? false : (input.action !== 'read' && !(input.action === 'frame' && screencastActive));
  const image = needImage ? (await page.screenshot({ type: 'jpeg', quality, timeout: 10000 })).toString('base64') : undefined;
  const status = await pageState(page);
  return {
    url: page.url(),
    title: await page.title(),
    viewport: page.viewportSize(),
    status,
    streaming: screencastActive,
    ...(image ? { image } : {}),
    ...(input.action === 'read' && status === 'loading' ? { guidance: 'Page is still loading. Wait briefly before reopening.' } : {}),
    ...meta,
    ...details,
  };
}

if (process.argv[3] === '--serve') {
  ensureStreamServer();
  const { createInterface } = await import('node:readline');
  const lines = createInterface({ input: process.stdin, crlfDelay: Infinity });
  for await (const line of lines) {
    try {
      const result = await main(JSON.parse(line));
      process.stdout.write(JSON.stringify({ ok: true, result }) + '\n');
    } catch (e) {
      process.stdout.write(JSON.stringify({ ok: false, error: 'Browser action failed. Try refreshing or reopening the page.' }) + '\n');
    }
  }
  process.exit(0);
}

let raw = '';
for await (const chunk of process.stdin) raw += chunk;
try {
  const result = await main(JSON.parse(raw));
  process.stdout.write(JSON.stringify(result) + '\n', () => process.exit(0));
} catch (e) {
  const message = raw.includes('"type"') ? 'Could not enter text into the page.' : String(e).slice(0, 1000);
  process.stderr.write(message + '\n', () => process.exit(1));
}
