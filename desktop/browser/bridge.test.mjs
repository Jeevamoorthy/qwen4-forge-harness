import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { promisify } from 'node:util';
import { chromium } from 'playwright-core';

const exec = promisify(execFile);
const candidates = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles, process.env.LOCALAPPDATA]
  .filter(Boolean).flatMap(p => [join(p, 'Microsoft', 'Edge', 'Application', 'msedge.exe'), join(p, 'Google', 'Chrome', 'Application', 'chrome.exe')]);
const exe = process.env.FORGE_TEST_BROWSER || candidates.find(existsSync);
if (!exe) throw new Error('Set FORGE_TEST_BROWSER to an Edge or Chrome executable.');
const profile = mkdtempSync(join(tmpdir(), 'forge-browser-test-'));
const server = createServer((req, res) => {
  res.setHeader('Content-Type', 'text/html');
  res.end(req.url === '/next' ? '<h1>Next page</h1>' : '<h1>Test page</h1><a href="/next">Next</a><input type="password">');
});
await new Promise(r => server.listen(0, '127.0.0.1', r));
const base = 'http://127.0.0.1:' + server.address().port;
const child = spawn(exe, ['--headless=new', '--remote-debugging-port=0', '--user-data-dir=' + profile,
  '--no-first-run', '--no-default-browser-check', 'about:blank'], { stdio: 'ignore' });
let browser;
try {
  for (let i = 0; i < 80 && !existsSync(join(profile, 'DevToolsActivePort')); i++)
    await new Promise(r => setTimeout(r, 250));
  const [port, path] = readFileSync(join(profile, 'DevToolsActivePort'), 'utf8').trim().split(/\r?\n/);
  browser = await chromium.connectOverCDP('ws://127.0.0.1:' + port + path);
  const bridge = async (action, value = '') => (await exec(process.execPath,
    [resolve('desktop/browser/bridge.mjs'), action, profile, value], { timeout: 35000 })).stdout.trim();
  await bridge('open', base);
  const first = JSON.parse(await bridge('read'));
  assert.match(first.text, /Test page/);
  assert.equal(first.elements.some(e => e.type === 'password'), false);
  await bridge('click', first.elements.find(e => e.label === 'Next').ref);
  assert.match(JSON.parse(await bridge('read')).text, /Next page/);
  await assert.rejects(() => bridge('open', 'file:///etc/passwd'));
  console.log('Browser bridge integration passed.');
} finally {
  if (browser) await browser.close().catch(() => {});
  child.kill();
  await new Promise(r => server.close(r));
  // Only remove the temporary profile created above.
  if (resolve(profile).startsWith(resolve(tmpdir(), 'forge-browser-test-')))
    rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
}
