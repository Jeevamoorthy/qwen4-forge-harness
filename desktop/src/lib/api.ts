import type { ArtifactItem, FileEntry, McpServerInfo, ModelInfo, PermissionMode, SessionSummary, Telemetry } from './types';

// Inside Tauri v2, call localhost:8080 directly; in browser fallback, use same-origin.
const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
export const API_BASE = isTauri ? 'http://127.0.0.1:8080' : '';

async function req<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    ...init,
    headers: { 'Content-Type': 'application/json', ...(init?.headers ?? {}) },
  });
  if (!res.ok) {
    const txt = await res.text().catch(() => res.statusText);
    throw new Error(`${res.status}: ${txt}`);
  }
  return res.json() as Promise<T>;
}

export const api = {
  extractPdf: (data: string) => req<{ text: string }>('/api/documents/extract', { method: 'POST', body: JSON.stringify({ data }) }),
  lastSession: () => req<{ session_id: string | null }>('/api/ui/session'),
  rememberSession: (session_id: string) => req('/api/ui/session', { method: 'POST', body: JSON.stringify({ session_id }) }),
  search: (q: string) => req<{ results: Array<{ session_id: string; snippet: string }> }>(`/search?q=${encodeURIComponent(q)}`),
  openUrl: (url: string) => req<{ ok: boolean }>('/api/browser/open', { method: 'POST', body: JSON.stringify({ url }) }),
  visitSite: (prompt: string, session_id?: string) => req<{ ok: boolean; url: string }>('/api/browser/visit', { method: 'POST', body: JSON.stringify({ prompt, session_id }) }),
  browserPane: (action: Record<string, unknown>) => req<{ url?: string; title?: string; image?: string; status?: string; focus?: string | null; viewport?: { width: number; height: number }; closed?: boolean }>(
    '/api/browser/pane', { method: 'POST', body: JSON.stringify(action) }),
  changes: () => req<{ repo: boolean; branch: string; root: string; count?: number; files: Array<{ status: string; path: string }> }>('/api/workspace/changes'),
  sessions: () => req<{ sessions: SessionSummary[] }>('/api/sessions'),
  createSession: (title = 'New session') =>
    req<{ id: string; title: string }>('/api/sessions', { method: 'POST', body: JSON.stringify({ title }) }),
  getSession: (id: string) =>
    req<{
      id: string;
      messages: Array<{
        id: number;
        role: string;
        content: string;
        images?: string[];
        extracted_steps?: Array<{ index: number; kind: 'thinking' | 'tool'; title: string; raw: string; done: boolean }>;
        created_at: number;
      }>;
      steps: Array<{ turn_id: string; index: number; kind: 'thinking' | 'tool'; title: string; raw: string; status: string }>;
      artifacts: ArtifactItem[];
    }>(`/api/sessions/${encodeURIComponent(id)}`),
  deleteSession: (id: string) => req(`/api/sessions/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  editMessage: (sessionId: string, msgId: string, content: string) =>
    req(`/api/sessions/${encodeURIComponent(sessionId)}/messages/${encodeURIComponent(msgId)}`, { method: 'PATCH', body: JSON.stringify({ content }) }),
  deleteMessage: (sessionId: string, msgId: string) =>
    req(`/api/sessions/${encodeURIComponent(sessionId)}/messages/${encodeURIComponent(msgId)}`, { method: 'DELETE' }),

  fileTree: (root?: string) =>
    req<{ root: string; entries: FileEntry[] }>(`/api/files/tree${root ? `?root=${encodeURIComponent(root)}` : ''}`),
  readFile: (path: string) => req<{ path: string; content: string }>(`/api/files/read?path=${encodeURIComponent(path)}`),
  saveFile: (path: string, content: string, original: string) =>
    req('/api/files/save', { method: 'POST', body: JSON.stringify({ path, content, original }) }),
  setFolder: (path: string) => req<{ folder: string }>('/api/folder', { method: 'POST', body: JSON.stringify({ path }) }),

  runTurn: (body: {
    session_id: string;
    replay_message_id?: number;
    prompt: string;
    images?: string[];
    mode: PermissionMode;
    tools_enabled: boolean;
    web_search_enabled: boolean;
  }) => req<{ ok: boolean; session_id: string }>('/api/agent/run', { method: 'POST', body: JSON.stringify(body) }),
  approve: (approval_id: string, decision: 'allow_once' | 'allow_session' | 'deny') =>
    req('/api/agent/approve', { method: 'POST', body: JSON.stringify({ approval_id, decision }) }),
  cancel: (session_id: string) =>
    req('/api/agent/cancel', { method: 'POST', body: JSON.stringify({ session_id }) }),

  undoTurn: (session_id: string, turn_id: string) =>
    req<{ ok: boolean; reverted: string[] }>('/api/snapshots/undo_turn', {
      method: 'POST',
      body: JSON.stringify({ session_id, turn_id }),
    }),
  revertFile: (session_id: string, turn_id: string, path: string) =>
    req<{ ok: boolean }>('/api/snapshots/revert_file', {
      method: 'POST',
      body: JSON.stringify({ session_id, turn_id, path }),
    }),

  getArtifact: (id: string) => req<ArtifactItem>(`/api/artifacts/${encodeURIComponent(id)}`),
  plugins: () => req<{ plugins: Array<{ name: string; description?: string; source?: string }> }>('/api/plugins'),
  skills: () => req<{ skills: Array<{ name: string; description?: string; path?: string; source?: string }> }>('/api/skills'),
  installPlugin: (url: string) =>
    req('/api/plugins/install', { method: 'POST', body: JSON.stringify({ url, install_deps: true }) }),
  removePlugin: (name: string) =>
    req('/api/plugins/remove', { method: 'POST', body: JSON.stringify({ name }) }),
  models: () => req<{ models: ModelInfo[]; active: string }>('/api/models'),
  switchModel: (body: { file: string; ctx: number; vision: boolean; mmproj?: string | null }) =>
    req<{ ok: boolean; model: string }>('/api/models/switch', { method: 'POST', body: JSON.stringify(body) }),
  mcpServers: () => req<{ servers: McpServerInfo[]; qee: Record<string, unknown> }>('/api/mcp/servers'),
  telemetry: () => req<Telemetry>('/api/telemetry'),
  engineStatus: () => req<{ online: boolean; starting?: boolean; error?: string | null; processing?: boolean | null; upstream: string }>('/api/engine/status'),
  engineStart: (ctx = 65536, vision = false) =>
    req('/api/engine/start', { method: 'POST', body: JSON.stringify({ ctx, vision }) }),
  engineStop: () => req('/api/engine/stop', { method: 'POST' }),
};

export function openAgentStream(sessionId: string, onEvent: (ev: { event: string; data: Record<string, unknown> }) => void) {
  const es = new EventSource(`${API_BASE}/api/agent/stream?session_id=${encodeURIComponent(sessionId)}`);
  es.onmessage = (e) => {
    try {
      const parsed = JSON.parse(e.data) as { event: string; data: Record<string, unknown> };
      onEvent(parsed);
    } catch {
      // ignore keepalive comments
    }
  };
  return es;
}
