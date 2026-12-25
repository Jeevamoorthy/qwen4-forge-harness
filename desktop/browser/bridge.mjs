import { chromium } from 'playwright-core';
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { randomUUID } from 'node:crypto';

const [action, profile, value = ''] = process.argv.slice(2);
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
function webUrl(raw) {
  const url = new URL(raw);
  if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password)
    throw new Error('Use an HTTP(S) URL without credentials.');
  return url.href;
}
async function connect() {
  const file = join(profile, 'DevToolsActivePort');
  try {
    const [port, path] = readFileSync(file, 'utf8').trim().split(/\r?\n/);
    if (!/^\d+$/.test(port) || !path?.startsWith('/devtools/browser/')) return null;
    return await chromium.connectOverCDP('ws://127.0.0.1:' + port + path, { timeout: 1500 });
  } catch { return null; }
}
async function targetId(context, page) {
  const cdp = await context.newCDPSession(page);
  try { return (await cdp.send('Target.getTargetInfo')).targetInfo.targetId; }
  finally { await cdp.detach(); }
}
async function selectedPage(context) {
  try {
    const id = readFileSync(join(profile, 'forge-active-page.txt'), 'utf8').trim();
    for (const page of context.pages()) {
      if (!page.isClosed() && await targetId(context, page) === id) return page;
    }
  } catch { /* The selected tab was closed. */ }
  return null;
}
async function selectPage(context, page) {
  writeFileSync(join(profile, 'forge-active-page.txt'), await targetId(context, page));
}
async function main() {
  if (!['open', 'read', 'click'].includes(action) || !profile) throw new Error('Invalid browser action.');
  const target = action === 'open' ? webUrl(value) : '';
  let browser = await connect();
  if (!browser && action !== 'open') throw new Error('No Forge browser is open. Open a site first.');
  if (!browser) {
    const bases = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles, process.env.LOCALAPPDATA].filter(Boolean);
    const exe = bases.flatMap(base => [
      join(base, 'Microsoft', 'Edge', 'Application', 'msedge.exe'),
      join(base, 'Google', 'Chrome', 'Application', 'chrome.exe')
    ]).find(existsSync);
    if (!exe) throw new Error('Install Microsoft Edge or Google Chrome to use the Forge browser.');
    mkdirSync(profile, { recursive: true });
    const child = spawn(exe, ['--remote-debugging-port=0', '--user-data-dir=' + profile,
      '--no-first-run', '--no-default-browser-check', '--disable-background-networking', 'about:blank'], { detached: true, stdio: 'ignore', windowsHide: false });
    child.on('error', () => {});
    child.unref();
    for (let i = 0; i < 60 && !browser; i++) { await sleep(250); browser = await connect(); }
    if (!browser) throw new Error('Browser did not expose its local debugging endpoint.');
  }
  const context = browser.contexts()[0];
  if (!context) throw new Error('Browser context unavailable.');
  let page = await selectedPage(context);
  if (!page && action !== 'open') throw new Error('The selected Forge browser tab was closed. Open a site first.');
  if (!page) page = await context.newPage();
  if (action === 'open') {
    await page.goto(target, { waitUntil: 'domcontentloaded', timeout: 25000 });
    await selectPage(context, page);
    await page.bringToFront();
    return 'Opened in the Forge browser: ' + page.url() + '. Sign in yourself if needed.';
  }
  if (action === 'click') {
    if (!/^forge-[a-f0-9-]+$/.test(value)) throw new Error('Invalid element reference. Read the page again.');
    const item = page.locator('[data-forge-ref="' + value + '"]');
    if (await item.count() !== 1) throw new Error('Element is no longer available. Read the page again.');
    const before = new Set(context.pages());
    await item.click({ timeout: 10000 });
    const popup = context.pages().find(p => !before.has(p));
    if (popup) { page = popup; await selectPage(context, page); }
    return 'Clicked. Current URL: ' + page.url();
  }
  const snapshot = await page.evaluate(seed => {
    document.querySelectorAll('[data-forge-ref]').forEach(el => el.removeAttribute('data-forge-ref'));
    const elements = [];
    for (const el of document.querySelectorAll('a[href],button,input:not([type=password]),textarea,select')) {
      const rect = el.getBoundingClientRect();
      if (!rect.width || !rect.height || getComputedStyle(el).visibility === 'hidden') continue;
      if (elements.length >= 80) break;
      const ref = 'forge-' + seed + '-' + elements.length;
      el.setAttribute('data-forge-ref', ref);
      elements.push({ ref, tag: el.tagName.toLowerCase(), type: el.getAttribute('type'),
        label: (el.innerText || el.getAttribute('aria-label') || el.getAttribute('placeholder') || '').slice(0, 160),
        href: el.tagName === 'A' ? el.href : undefined });
    }
    return { title: document.title, text: (document.body?.innerText || '').slice(0, 12000), elements };
  }, randomUUID());
  return JSON.stringify({ url: page.url(), ...snapshot });
}
try {
  const result = await main();
  // Disconnect without closing the user's browser or its signed-in session.
  process.stdout.write(result + '\n', () => process.exit(0));
} catch (error) {
  process.stderr.write(String(error) + '\n', () => process.exit(1));
}
