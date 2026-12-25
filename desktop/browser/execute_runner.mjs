#!/usr/bin/env node
// Isolated child-process JS runner for Qwen4 Forge `execute` code mode.
// Launched by Rust with stripped env, --max-old-space-size=128, and hard kill-on-timeout.
import vm from 'node:vm';
import { createRpcClient } from './rpc_client.mjs';
import { createBrowserSdk } from './browser_sdk.js';

const MAX_OUTPUT_BYTES = 512 * 1024;

function truncateJson(payload) {
  const s = JSON.stringify(payload);
  if (s.length <= MAX_OUTPUT_BYTES) return s;
  return JSON.stringify({
    ok: payload.ok,
    truncated: true,
    error: payload.error,
    value: String(JSON.stringify(payload.value ?? '')).slice(0, MAX_OUTPUT_BYTES - 1024),
    logs: (payload.logs || []).slice(0, 50),
    elapsed_ms: payload.elapsed_ms,
  });
}

async function main() {
  let raw = '';
  for await (const chunk of process.stdin) raw += chunk;
  const input = JSON.parse(raw);

  const started = Date.now();
  const logs = [];
  const pushLog = (level, args) => {
    if (logs.length >= 100) return;
    logs.push({
      level,
      message: args.map((a) => (typeof a === 'string' ? a : JSON.stringify(a))).join(' ').slice(0, 1000),
    });
  };

  const rpc = createRpcClient({
    rpcUrl: input.rpc_url,
    token: input.rpc_token,
    defaultTimeoutMs: input.timeout_ms || 15_000,
  });

  const searchTools = async ({ namespace, query } = {}) => {
    const u = new URL(`${input.rpc_url.replace(/\/+$/, '')}/plugin/search`);
    if (namespace) u.searchParams.set('namespace', namespace);
    if (query) u.searchParams.set('query', query);
    const res = await fetch(u, {
      headers: { 'X-Forge-Browser-Token': input.rpc_token },
    });
    if (!res.ok) throw new Error(`[SEARCH_ERROR] HTTP ${res.status}`);
    return res.json();
  };

  const tools = Object.freeze({
    browser: Object.freeze(createBrowserSdk(rpc)),
    search: searchTools,
  });

  const context = vm.createContext({
    tools,
    console: {
      log: (...a) => pushLog('log', a),
      warn: (...a) => pushLog('warn', a),
      error: (...a) => pushLog('error', a),
    },
    URL,
    JSON,
    Math,
    Date,
    Array,
    Object,
    String,
    Number,
    Boolean,
    RegExp,
    Map,
    Set,
    Promise,
  }, {
    codeGeneration: { strings: false, wasm: false },
  });

  try {
    const script = new vm.Script(`(async () => {\n${input.code || ''}\n})()`, {
      filename: 'forge-execute.js',
    });
    const value = await script.runInContext(context, {
      timeout: Math.max(200, Math.min(30_000, Number(input.timeout_ms) || 15_000)),
    });
    process.stdout.write(truncateJson({
      ok: true,
      value: value === undefined ? null : value,
      logs,
      elapsed_ms: Date.now() - started,
    }) + '\n');
  } catch (err) {
    process.stdout.write(truncateJson({
      ok: false,
      error: {
        code: err?.code || 'EXECUTE_ERROR',
        message: String(err?.message || err).slice(0, 2000),
      },
      logs,
      elapsed_ms: Date.now() - started,
    }) + '\n');
    process.exitCode = 1;
  }
}

main().catch((err) => {
  process.stdout.write(JSON.stringify({
    ok: false,
    error: { code: 'RUNNER_ERROR', message: String(err?.message || err) },
  }) + '\n');
  process.exit(1);
});
