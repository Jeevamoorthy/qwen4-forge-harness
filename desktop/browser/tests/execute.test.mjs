import assert from 'node:assert/strict';
import http from 'node:http';
import { spawn } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const runner = join(__dirname, '..', 'execute_runner.mjs');
const TOKEN = 'test-secret-token-123';

const server = http.createServer(async (req, res) => {
  if (req.headers['x-forge-browser-token'] !== TOKEN) {
    res.writeHead(401, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ ok: false, error: { code: 'UNAUTHORIZED', message: 'bad token' } }));
    return;
  }
  let body = '';
  for await (const c of req) body += c;
  const rpc = JSON.parse(body);

  let result = null;
  if (rpc.method === 'tabs.list') {
    result = [{ id: 'tab_001', url: 'https://in.indeed.com/', title: 'Indeed' }];
  } else if (rpc.method === 'browser.snapshot') {
    result = { tab_id: rpc.tab_id, generation: 2, elements: [{ ref: '@e1', role: 'textbox', name: 'Email' }] };
  } else if (rpc.method === 'browser.fill_form') {
    result = { ok: true, filled: rpc.params.fields.length };
  } else {
    result = { method: rpc.method, tab_id: rpc.tab_id, params: rpc.params };
  }

  res.writeHead(200, { 'Content-Type': 'application/json' });
  res.end(JSON.stringify({ request_id: rpc.request_id, ok: true, result, elapsed_ms: 1 }));
});

await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
const port = server.address().port;

function runCode(code, token = TOKEN, timeoutMs = 5000) {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, ['--max-old-space-size=128', runner], {
      env: { PATH: process.env.PATH },
      stdio: ['pipe', 'pipe', 'pipe'],
    });
    let out = '';
    child.stdout.on('data', (d) => { out += d; });
    child.on('close', () => resolve(JSON.parse(out.trim())));
    child.stdin.end(JSON.stringify({ code, rpc_url: `http://127.0.0.1:${port}`, rpc_token: token, timeout_ms: timeoutMs }));
  });
}

// 1. Multi-step chaining in one execute call
const r1 = await runCode(`
  const tabs = await tools.browser.tabs.list();
  const tabID = tabs[0].id;
  const snap = await tools.browser.snapshot({ tabID });
  const filled = await tools.browser.fill_form({ tabID, fields: [{ ref: '@e1', value: 'user@example.com' }] });
  console.log('filled ok');
  return { tabID, generation: snap.generation, filled: filled.filled };
`);
assert.equal(r1.ok, true);
assert.equal(r1.value.tabID, 'tab_001');
assert.equal(r1.value.generation, 2);
assert.equal(r1.value.filled, 1);
assert.equal(r1.logs[0].message, 'filled ok');

// 2. Sandbox isolation: no process/require access inside context
const r2 = await runCode(`return typeof process;`);
assert.equal(r2.ok, true);
assert.equal(r2.value, 'undefined');

// 3. Unauthorized token rejected
const r3 = await runCode(`return await tools.browser.tabs.list();`, 'wrong-token');
assert.equal(r3.ok, false);
assert.equal(r3.error.code, 'UNAUTHORIZED');

// 4. Synchronous infinite loop terminated by timeout
const r4 = await runCode(`while (true) {}`, TOKEN, 300);
assert.equal(r4.ok, false);

server.close();
console.log('execute.test.mjs passed');
