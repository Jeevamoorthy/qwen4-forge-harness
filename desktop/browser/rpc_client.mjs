import { randomUUID } from 'node:crypto';

/**
 * Authenticated, correlated HTTP RPC client for the Forge Browser RPC Hub.
 */
export function createRpcClient({ rpcUrl, token, defaultTimeoutMs = 15_000 }) {
  if (!rpcUrl || !token) {
    throw new Error('Browser RPC client requires rpcUrl and token.');
  }
  const endpoint = `${rpcUrl.replace(/\/+$/, '')}/rpc`;

  return async function call(method, { tabID = null, params = {}, timeoutMs = defaultTimeoutMs } = {}) {
    const request_id = `req_${randomUUID()}`;
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), Math.max(200, Math.min(60_000, Number(timeoutMs) || defaultTimeoutMs)));

    try {
      const res = await fetch(endpoint, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          'X-Forge-Browser-Token': token,
        },
        body: JSON.stringify({
          request_id,
          tab_id: tabID ?? null,
          method,
          params,
          timeout_ms: timeoutMs,
        }),
        signal: controller.signal,
      });

      const body = await res.json().catch(() => null);
      if (!res.ok || !body || body.ok === false) {
        const code = body?.error?.code || (res.status === 401 ? 'UNAUTHORIZED' : 'INTERNAL');
        const message = body?.error?.message || `RPC HTTP ${res.status}`;
        const err = new Error(`[${code}] ${message}`);
        err.code = code;
        err.request_id = request_id;
        throw err;
      }
      return body.result;
    } catch (e) {
      if (e?.name === 'AbortError') {
        const err = new Error(`[TIMEOUT] Browser RPC "${method}" timed out after ${timeoutMs}ms.`);
        err.code = 'TIMEOUT';
        throw err;
      }
      throw e;
    } finally {
      clearTimeout(timer);
    }
  };
}
