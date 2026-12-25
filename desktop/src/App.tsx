import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowUp,
  AtSign,
  Check,
  FileDiff,
  Globe,
  Moon,
  Paperclip,
  PanelLeft,
  PanelRight,
  Pencil,
  RotateCcw,
  RotateCw,
  Settings,
  ShieldAlert,
  Sparkles,
  Square,
  Sun,
  Trash2,
  Wrench,
} from 'lucide-react';
import { api, openAgentStream } from './lib/api';
import type {
  ApprovalRequest,
  ChatMessage,
  FileEntry,
  PermissionMode,
  RightTab,
  SessionSummary,
  Telemetry,
  ThemeMode,
} from './lib/types';
import { LeftRail } from './components/LeftRail';
import { LinkText } from './components/WebLinks';
import { MarkdownText } from './components/MarkdownText';
import { SettingsModal } from './components/SettingsModal';
import { ThinkingTimeline } from './components/ThinkingTimeline';
import { SummaryPanel } from './components/SummaryPanel';
import { RightPane } from './components/RightPane';
import { CommandPalette } from './components/CommandPalette';

function resolveDark(mode: ThemeMode) {
  if (mode === 'system') return window.matchMedia?.('(prefers-color-scheme: dark)').matches ?? true;
  return mode === 'dark';
}

function stripEmptyThink(s: string) {
  return s.replace(/<think>\s*<\/think>/gi, '').trim();
}

function isLiveSiteRequest(text: string) {
  return /^\s*(?:(?:please|can you|could you)\s+)?(?:open|visit|go to)\s+/i.test(text) &&
    /https?:\/\/|\b(?:wellfound|github|workatastartup)\b/i.test(text);
}

function UserMessageText({ text }: { text: string }) {
  const [expanded, setExpanded] = useState(false);
  if (text.length < 3000) return <LinkText text={text} />;
  return <div>
    <div>{expanded ? text : text.slice(0, 700) + '…'}</div>
    <button className="mt-2 text-xs underline" onClick={() => setExpanded(v => !v)}>
      {expanded ? 'Show less' : `Show full text · ${text.length.toLocaleString()} chars`}
    </button>
  </div>;
}

export default function App() {
  const [themeMode, setThemeMode] = useState<ThemeMode>(() => (localStorage.getItem('q4_theme') as ThemeMode) || 'dark');
  const dark = resolveDark(themeMode);

  const [summaryOpen, setSummaryOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [railOpen, setRailOpen] = useState(true);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [sessionId, setSessionId] = useState('default');
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [files, setFiles] = useState<FileEntry[]>([]);
  const [workspace, setWorkspace] = useState('');
  const [telemetry, setTelemetry] = useState<Telemetry | null>(null);

  const [prompt, setPrompt] = useState('');
  const [images, setImages] = useState<Array<{ id: number; data: string; name: string }>>([]);
  const [imageError, setImageError] = useState('');
  const [extracting, setExtracting] = useState(false);
  const [siteNotice, setSiteNotice] = useState<{ id: string; text: string } | null>(null);
  const [openingSite, setOpeningSite] = useState<string | null>(null);
  const imageInput = useRef<HTMLInputElement>(null);
  const addImages = async (files: File[]) => {
    setImageError('');
    const accepted: Array<{ id: number; data: string; name: string }> = [];
    for (const file of files) {
      if (file.type === 'application/pdf' || /\.pdf$/i.test(file.name)) {
        if (file.size > 20_000_000) { setImageError('PDF must be at most 20 MB.'); continue; }
        setExtracting(true);
        try {
          const data = await new Promise<string>((resolve, reject) => {
            const reader = new FileReader();
            reader.onload = () => resolve(String(reader.result));
            reader.onerror = () => reject(new Error('PDF could not be read.'));
            reader.readAsDataURL(file);
          });
          const result = await api.extractPdf(data);
          setPastes(prev => [...prev, { id: Date.now() + Math.random(), name: file.name, text: `PDF: ${file.name}\n\n${result.text}` }]);
        } catch (e) { setImageError('PDF extraction failed: ' + String(e)); }
        finally { setExtracting(false); }
        continue;
      }
      if (!['image/png', 'image/jpeg', 'image/webp'].includes(file.type) || file.size > 5_000_000) {
        setImageError('Use PNG, JPEG or WebP images up to 5 MB each.'); continue;
      }
      try {
        const data = await new Promise<string>((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(String(reader.result));
          reader.onerror = () => reject(new Error('Image could not be read.'));
          reader.readAsDataURL(file);
        });
        accepted.push({ id: Date.now() + Math.random(), data, name: file.name || 'Pasted image' });
      } catch { setImageError('Image could not be read.'); }
    }
    setImages(prev => {
      if (prev.length + accepted.length > 4) setImageError('Attach at most four images.');
      return [...prev, ...accepted].slice(0, 4);
    });
  };
  const [pastes, setPastes] = useState<Array<{ id: number; text: string; name?: string }>>([]);
  const [expandedPaste, setExpandedPaste] = useState<number | null>(null);
  const [permMode, setPermMode] = useState<PermissionMode>('auto_edit');
  const [toolsEnabled, setToolsEnabled] = useState(true);
  const webSearch = true;
  const lastActivityRef = useRef(Date.now());
  const [streamConnected, setStreamConnected] = useState(true);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editDraft, setEditDraft] = useState('');
  const [editError, setEditError] = useState('');
  const [running, setRunning] = useState(false);
  const [approval, setApproval] = useState<ApprovalRequest | null>(null);
  const [atOpen, setAtOpen] = useState(false);
  const [splitPct, setSplitPct] = useState(46);

  const [tabs, setTabs] = useState<RightTab[]>([]);
  const [activeTabId, setActiveTabId] = useState<string | null>(null);
  const openWebTab = useCallback((raw: string, explicitTabId?: string, explicitTitle?: string) => {
    try {
      const url = new URL(raw);
      if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) return;
      if (url.origin === window.location.origin) return;
      const id = explicitTabId && explicitTabId.startsWith('tab_') ? explicitTabId : 'forge-live-browser';
      const tab: RightTab = { id, kind: 'web', title: explicitTitle || url.hostname, content: url.href };
      // Deduplicate by exact id OR same hostname so RightPane never shows two tabs for the same site.
      setTabs(prev => {
        const matchIdx = prev.findIndex(t => {
          if (t.kind !== 'web') return false;
          if (t.id === id) return true;
          try { return new URL(t.content).hostname.toLowerCase() === url.hostname.toLowerCase(); }
          catch { return false; }
        });
        if (matchIdx === -1) return [...prev, tab];
        const existing = prev[matchIdx];
        // Prefer real native tab_* id over placeholder 'forge-live-browser'.
        const keptId = id.startsWith('tab_') ? id : existing.id;
        const next = [...prev];
        next[matchIdx] = { ...tab, id: keptId };
        return next;
      });
      setActiveTabId(prev => {
        if (id.startsWith('tab_')) return id;
        return prev && prev.startsWith('tab_') ? prev : id;
      });
    } catch { /* Ignore invalid URLs. */ }
  }, []);
  useEffect(() => {
    const handler = (e: Event) => openWebTab((e as CustomEvent<string>).detail);
    window.addEventListener('forge-open-web', handler);
    return () => window.removeEventListener('forge-open-web', handler);
  }, [openWebTab]);

  // Auto-dock the RightPane whenever the agent opens a native WebView2 tab via RPC.
  useEffect(() => {
    if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) return;
    let alive = true;
    const seen = new Set<string>();
    const timer = setInterval(() => {
      const invoke = (window as unknown as {
        __TAURI_INTERNALS__?: { invoke?: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T> };
      }).__TAURI_INTERNALS__?.invoke;
      if (!invoke) return;
      void invoke<Array<{ id: string; url: string; title: string; active: boolean }>>('browser_tab_list')
        .then((nativeTabs) => {
          if (!alive || !Array.isArray(nativeTabs)) return;
          for (const nt of nativeTabs) {
            if (!seen.has(nt.id) && nt.url && nt.url !== 'about:blank') {
              seen.add(nt.id);
              openWebTab(nt.url, nt.id, nt.title || undefined);
            }
          }
        })
        .catch(() => {});
    }, 1500);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [openWebTab]);
  const [plugins, setPlugins] = useState<Array<{ name: string; description?: string; source?: string }>>([]);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsTab, setSettingsTab] = useState<'models' | 'plugins' | 'mcp' | 'general'>('models');
  const [showTps, setShowTps] = useState<boolean>(() => localStorage.getItem('q4_show_tps') !== '0');
  const [startingEngine, setStartingEngine] = useState(false);
  const [engineProcessing, setEngineProcessing] = useState<boolean | null>(null);
  const [engineError, setEngineError] = useState('');
  const [ctxPreset, setCtxPreset] = useState(65536);
  const visionOn = true;

  const endRef = useRef<HTMLDivElement>(null);
  const transcriptRef = useRef<HTMLDivElement>(null);
  const followOutput = useRef(true);
  const liveTurnRef = useRef<string>('');

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', dark ? 'dark' : 'light');
    localStorage.setItem('q4_theme', themeMode);
  }, [dark, themeMode]);

  useEffect(() => {
    localStorage.setItem('q4_show_tps', showTps ? '1' : '0');
  }, [showTps]);

  const refreshSessions = useCallback(async () => {
    try {
      const r = await api.sessions();
      setSessions(r.sessions);
    } catch {
      // backend still booting
    }
  }, []);

  const refreshFiles = useCallback(async () => {
    try {
      const r = await api.fileTree();
      setFiles(r.entries);
      setWorkspace(r.root);
    } catch {
      // ignore
    }
  }, []);

  const refreshTelemetry = useCallback(async () => {
    try {
      const status = await api.engineStatus();
      setStartingEngine(!!status.starting);
      setEngineProcessing(status.processing ?? null);
      setEngineError(status.error || '');
      const t = await api.telemetry();
      setTelemetry(t);
      if (t.workspace) setWorkspace(t.workspace);
    } catch {
      setTelemetry(null);
    }
  }, []);

  useEffect(() => {
    refreshSessions();
    refreshFiles();
    refreshTelemetry();
    api.skills().then((r) => setPlugins(r.skills ?? [])).catch(() => {
      api.plugins().then((r) => setPlugins(r.plugins ?? [])).catch(() => {});
    });
    const id = setInterval(refreshTelemetry, 5000);
    return () => clearInterval(id);
  }, [refreshSessions, refreshFiles, refreshTelemetry]);

  const loadSession = useCallback(async (id: string, force = false) => {
    if (id === sessionId && !force) return;
    try {
      const data = await api.getSession(id);
      const mapped: ChatMessage[] = [];
      const segments: ChatMessage[][] = [];
      for (const m of data.messages) {
        if (m.role !== 'user' && m.role !== 'assistant') continue;
        if (m.role === 'user') segments.push([]);
        const clean = stripEmptyThink(m.content);
        const steps = (m.extracted_steps ?? []).filter(s => s.raw.trim().length > 0).map(s => ({
          turn_id: String(m.id), index: s.index, kind: s.kind, title: s.title, raw: s.raw, done: true
        }));
        if (!clean && !steps.length && !m.images?.length) continue;
        const item: ChatMessage = { id: String(m.id), role: m.role, content: clean, steps, images: m.images };
        mapped.push(item);
        if (m.role === 'assistant') segments[segments.length - 1]?.push(item);
      }
      const groups = new Map<string, typeof data.steps>();
      for (const step of data.steps ?? []) {
        const group = groups.get(step.turn_id) ?? [];
        group.push(step);
        groups.set(step.turn_id, group);
      }
      const turns = [...groups.values()].reverse();
      for (let i = segments.length - 1; i >= 0 && turns.length; i--) {
        const group = turns.shift()!;
        let target = segments[i][segments[i].length - 1];
        if (!target) {
          target = { id: 'steps-' + group[0].turn_id, role: 'assistant', content: '' };
          const users = mapped.filter(m => m.role === 'user');
          const user = users[i];
          const at = user ? mapped.indexOf(user) + 1 : mapped.length;
          mapped.splice(at, 0, target);
        }
        target.turn_id = group[0].turn_id;
        target.steps = group.map(s => ({ ...s, kind: s.kind as 'thinking' | 'tool', done: s.status === 'done' }));
      }
      setMessages(mapped);
    } catch (e) {
      window.alert('Could not load chat: ' + String(e));
      return;
    }
    setRunning(false);
    setApproval(null);
    liveTurnRef.current = '';
    setPastes([]);
    setImages([]);
    setImageError('');
    setSessionId(id);
  }, [sessionId]);

  const restoredSession = useRef(false);
  useEffect(() => {
    if (restoredSession.current) return;
    restoredSession.current = true;
    api.lastSession().then(r => { if (r.session_id) void loadSession(r.session_id, true); }).catch(() => {});
  }, [loadSession]);

  useEffect(() => {
    if (sessionId !== 'default') void api.rememberSession(sessionId).catch(() => {});
  }, [sessionId]);

  const newSession = useCallback(async () => {
    try {
      const s = await api.createSession();
      await refreshSessions();
      setRunning(false);
      setApproval(null);
      liveTurnRef.current = '';
      setSessionId(s.id);
      setMessages([]);
      setPastes([]);
      setImages([]);
      setPrompt('');
    } catch (e) { window.alert('Could not create session: ' + String(e)); }
  }, [refreshSessions]);

  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'k') {
        e.preventDefault(); setPaletteOpen(v => !v);
      }
    };
    window.addEventListener('keydown', handler);
    return () => window.removeEventListener('keydown', handler);
  }, []);

  useEffect(() => {
    const es = openAgentStream(sessionId, ({ event, data }) => {
      lastActivityRef.current = Date.now();
      if (event === 'session_ready') {
        const tid = String(data.turn_id ?? '');
        liveTurnRef.current = tid;
        setRunning(true);
        setMessages((prev) => [
          ...prev.filter((m) => m.turn_id !== tid),
          { id: tid, role: 'assistant', content: '', turn_id: tid, steps: [], diffs: [], artifacts: [] },
        ]);
        return;
      }
      const updateCurrent = (fn: (m: ChatMessage) => ChatMessage) => {
        setMessages((prev) => {
          const tid = liveTurnRef.current;
          const idx = [...prev].reverse().findIndex((m) => m.role === 'assistant' && m.turn_id === tid);
          if (idx === -1) return prev;
          const real = prev.length - 1 - idx;
          const next = prev.slice();
          next[real] = fn(next[real]);
          return next;
        });
      };

      if (event === 'step_started') {
        updateCurrent((m) => ({
          ...m,
          steps: [
            ...(m.steps ?? []),
            {
              turn_id: String(data.turn_id ?? ''),
              index: Number(data.index ?? 0),
              kind: (data.kind as 'thinking' | 'tool') ?? 'thinking',
              title: String(data.title ?? 'Working...'),
              raw: '',
              done: false,
            },
          ],
        }));
      } else if (event === 'step_title') {
        updateCurrent((m) => ({
          ...m,
          steps: (m.steps ?? []).map((s) => (s.index === Number(data.index) ? { ...s, title: String(data.title ?? s.title) } : s)),
        }));
      } else if (event === 'thinking_delta') {
        updateCurrent((m) => ({
          ...m,
          steps: (m.steps ?? []).map((s) => (s.index === Number(data.index) ? { ...s, raw: s.raw + String(data.delta ?? '') } : s)),
        }));
      } else if (event === 'step_completed') {
        updateCurrent((m) => ({
          ...m,
          steps: (m.steps ?? []).map((s) => (s.index === Number(data.index) ? { ...s, done: true } : s)),
        }));
      } else if (event === 'tool_call_completed') {
        const out = String(data.output ?? '');
        const toolName = String(data.tool_name ?? '');
        updateCurrent((m) => ({
          ...m,
          steps: (m.steps ?? []).map((s) => (s.index === Number(data.step_index) ? { ...s, raw: out, done: true } : s)),
        }));
        if (toolName.startsWith('browser_')) {
          window.dispatchEvent(new CustomEvent('forge-browser-refresh', { detail: { tool: toolName } }));
        }
      } else if (event === 'assistant_delta') {
        updateCurrent((m) => ({ ...m, content: m.content + String(data.delta ?? '') }));
      } else if (event === 'file_diff') {
        updateCurrent((m) => ({
          ...m,
          diffs: [
            ...(m.diffs ?? []),
            {
              turn_id: String(data.turn_id ?? ''),
              path: String(data.path ?? ''),
              diff: String(data.diff ?? ''),
              added: Number(data.added ?? 0),
              removed: Number(data.removed ?? 0),
            },
          ],
        }));
        refreshFiles();
      } else if (event === 'web_preview') {
        openWebTab(String(data.url ?? ''));
      } else if (event === 'artifact_created') {
        const art = {
          id: String(data.id ?? ''),
          turn_id: String(data.turn_id ?? ''),
          title: String(data.title ?? 'HTML Preview'),
          kind: String(data.kind ?? 'html'),
          path: data.path ? String(data.path) : null,
        };
        updateCurrent((m) => ({ ...m, artifacts: [...(m.artifacts ?? []), art] }));
        api.getArtifact(art.id).then((full) => {
          const tab: RightTab = { id: `art-${art.id}`, kind: 'artifact', title: full.title, content: full.content ?? '', artifactId: art.id, artifactKind: full.kind };
          setTabs((p) => (p.some((t) => t.id === tab.id) ? p : [...p, tab]));
          setActiveTabId(tab.id);
        }).catch(() => {});
      } else if (event === 'approval_required') {
        setApproval({
          approval_id: String(data.approval_id ?? ''),
          turn_id: String(data.turn_id ?? ''),
          tool_name: String(data.tool_name ?? ''),
          args: (data.args as Record<string, unknown>) ?? {},
          reason: String(data.reason ?? 'Confirmation required'),
        });
      } else if (event === 'run_completed') {
        setRunning(false);
        setApproval(null);
        void api.rememberSession(sessionId).catch(() => {});
        updateCurrent((m) => ({ ...m, tok_per_s: Number(data.tok_per_s ?? 0), runStatus: String(data.status ?? '') }));
        refreshSessions();
        refreshTelemetry();
        api.getSession(sessionId).then(data => {
          setMessages(prev => {
            const rows = [...data.messages];
            const next = [...prev];
            for (let i = next.length - 1; i >= 0; i--) {
              const m = next[i];
              let idx = rows.length - 1;
              while (idx >= 0 && !(rows[idx].role === m.role && rows[idx].content.trim() === m.content.trim())) idx--;
              if (idx >= 0) { next[i] = { ...m, id: String(rows[idx].id) }; rows.splice(idx, 1); }
            }
            return next;
          });
        }).catch(() => {});
      } else if (event === 'run_error') {
        updateCurrent((m) => ({ ...m, content: m.content + `\n\nError: ${String(data.error ?? 'unknown error')}` }));
      }
    });
    es.onopen = () => setStreamConnected(true);
    es.onerror = () => setStreamConnected(false);
    return () => es.close();
  }, [sessionId, refreshFiles, refreshSessions, refreshTelemetry, openWebTab]);

  useEffect(() => {
    const pane = transcriptRef.current;
    if (pane && followOutput.current) pane.scrollTop = pane.scrollHeight;
  }, [messages, running]);

  const sendText = async (raw: string, attached: string[] = []) => {
    const text = raw.trim() || (attached.length ? 'Describe the attached image.' : '');
    if (!text || running) return;
    followOutput.current = true;
    setRunning(true);
    lastActivityRef.current = Date.now();
    setPrompt('');
    setAtOpen(false);
    setMessages((prev) => [...prev, { id: `u-${Date.now()}`, role: 'user', content: text, images: attached }]);
    try {
      await api.runTurn({ session_id: sessionId, prompt: text, images: attached, mode: permMode, tools_enabled: toolsEnabled, web_search_enabled: webSearch });
    } catch (e) {
      setRunning(false);
      setMessages((prev) => [...prev, { id: `err-${Date.now()}`, role: 'assistant', content: `Request failed: ${(e as Error).message}` }]);
    }
  };

  const send = () => {
    if (running || extracting || (!prompt.trim() && !pastes.length && !images.length)) return;
    const full = [prompt.trim(), ...pastes.map(p => p.text)].filter(Boolean).join("\n\n");
    setPastes([]);
    setExpandedPaste(null);
    const attached = images.map(i => i.data);
    setImages([]);
    setImageError('');
    void sendText(full, attached);
  };

  const reloadMessage = async (user: ChatMessage) => {
    if (running || !/^\d+$/.test(user.id)) return;
    lastActivityRef.current = Date.now();
    setRunning(true);
    try {
      await api.runTurn({ session_id: sessionId, prompt: user.content, replay_message_id: Number(user.id),
        mode: permMode, tools_enabled: toolsEnabled, web_search_enabled: webSearch });
    } catch (e) {
      setRunning(false);
      setEditError(String(e));
      window.alert(`Reload failed: ${String(e)}`);
    }
  };

  const retryTurn = (idx: number) => {
    const prevUser = [...messages.slice(0, idx)].reverse().find(m => m.role === 'user');
    if (prevUser) void reloadMessage(prevUser);
  };

  const deleteMsg = async (msg: ChatMessage) => {
    if (/^\d+$/.test(msg.id)) {
      try { await api.deleteMessage(sessionId, msg.id); }
      catch (e) { window.alert('Could not delete message: ' + String(e)); return; }
    }
    setMessages((prev) => prev.filter((m) => m.id !== msg.id));
  };

  const openFileTab = async (path: string) => {
    try {
      const r = await api.readFile(path);
      const id = `file-${path}`;
      const tab: RightTab = { id, kind: 'code', title: path.split('/').pop() ?? path, path, content: r.content };
      setTabs((p) => p.some((t) => t.id === id) ? p : [...p, tab]);
      setActiveTabId(id);
    } catch {
      // ignore binary
    }
  };

  const openDiffTab = (path: string, diff: string, turnId: string) => {
    const id = `diff-${turnId}-${path}`;
    const tab: RightTab = { id, kind: 'diff', title: path.split('/').pop() ?? path, path, content: diff, turnId };
    setTabs((p) => (p.some((t) => t.id === id) ? p : [...p, tab]));
    setActiveTabId(id);
  };

  const openArtifactTab = async (id: string) => {
    const full = await api.getArtifact(id);
    const tid = `art-${id}`;
    const tab: RightTab = { id: tid, kind: 'artifact', title: full.title, content: full.content ?? '', artifactId: id, artifactKind: full.kind };
    setTabs((p) => (p.some((t) => t.id === tid) ? p : [...p, tab]));
    setActiveTabId(tid);
  };

  const fileSuggestions = useMemo(() => files.filter((f) => !f.is_dir).slice(0, 12), [files]);
  const slashMatch = prompt.match(/(?:^|\s)\/([a-zA-Z0-9_-]*)$/);
  const slashQuery = slashMatch ? slashMatch[1].toLowerCase() : null;
  const slashItems = useMemo(() => {
    if (slashQuery === null) return [];
    const builtins = [
      { name: 'new', description: 'Start a fresh session', source: 'builtin' },
      { name: 'compact', description: 'Compact conversation memory', source: 'builtin' },
      { name: 'clear', description: 'Clear current view', source: 'builtin' },
    ];
    const all = [...plugins, ...builtins];
    return all.filter((item) => item.name.toLowerCase().includes(slashQuery)).slice(0, 12);
  }, [slashQuery, plugins]);
  const shortWs = workspace.split(/[\\/]/).filter(Boolean).pop() || 'workspace';
  const activeTitle = sessions.find((s) => s.id === sessionId)?.title ?? 'New session';
  const activeModelShort = (telemetry?.active_model ?? 'Qwen4-35B-A3B')
    .replace('-00001-of-00002', '')
    .replace('-abliterated-UD-Q3_K_XL', '')
    .replace('.gguf', '');
  const vramText = telemetry?.vram ? `${(telemetry.vram.used_mib / 1024).toFixed(1)}/${(telemetry.vram.total_mib / 1024).toFixed(1)} GB` : '';
  const fmtCtx = (n: number) => (n >= 1000 ? `${(n / 1024).toFixed(n % 1024 === 0 ? 0 : 1)}k` : String(n));
  const ctxPct = telemetry?.ctx_size && telemetry?.ctx_used ? telemetry.ctx_used / telemetry.ctx_size : 0;
  const ctxText = telemetry?.ctx_size
    ? telemetry.ctx_used
      ? `${fmtCtx(telemetry.ctx_used)}/${fmtCtx(telemetry.ctx_size)} ctx`
      : `${fmtCtx(telemetry.ctx_size)} ctx`
    : '';

  return (
    <div className="h-screen w-screen flex flex-col overflow-hidden" style={{ background: 'var(--bg)', color: 'var(--text)' }}>
      {paletteOpen && <CommandPalette sessions={sessions} files={files} onClose={() => setPaletteOpen(false)}
        onSession={id => void loadSession(id)} onFile={path => void openFileTab(path)}
        onNew={() => void newSession()} onSettings={() => setSettingsOpen(true)} />}
      {/* Clean hairline top bar */}
      <header className="h-10 shrink-0 px-3 flex items-center justify-between border-b glass z-10" style={{ borderColor: 'var(--border)' }}>
        <div className="flex items-center gap-2 min-w-0">
          <button
            onClick={() => setRailOpen((v) => !v)}
            className="pressable p-1 rounded-md hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
            title="Toggle sidebar"
          >
            <PanelLeft className="w-4 h-4" />
          </button>
          <img src="/logo.svg" alt="Qwen4" className="w-4 h-4 rounded-[4px] shrink-0" />
          <span className="text-[12.5px] text-[var(--text-dim)] truncate">{shortWs}</span>
          <span className="text-[var(--text-dim)]">/</span>
          <span className="text-[12.5px] font-medium truncate max-w-[300px]">{activeTitle}</span>
        </div>

        <div className="flex items-center gap-2 text-[11px] tabular text-[var(--text-dim)]">
          <button onClick={() => setPaletteOpen(true)} title="Search chats, files and actions (Ctrl+K)"
            className="pressable px-2 py-1 rounded-md hover:bg-[var(--bg-hover)]">Search</button>
          <button
            onClick={() => {
              setSettingsTab('models');
              setSettingsOpen(true);
            }}
            className="pressable px-2 py-0.5 rounded-md border hover:bg-[var(--bg-hover)] text-[var(--text-muted)] max-w-[160px] truncate"
            style={{ borderColor: 'var(--border)' }}
            title="Switch model"
          >
            {activeModelShort}
          </button>
          <span className="inline-flex items-center gap-1.5">
            <span className="w-1.5 h-1.5 rounded-full" style={{ background: telemetry?.engine_online ? 'var(--success)' : 'var(--warn)' }} />
            {telemetry?.model_mismatch ? 'Model mismatch' : telemetry?.engine_online ? 'Ready' : 'Offline'}
          </span>
          {vramText && <span className="hidden sm:inline">{vramText}</span>}
          {ctxText && <span className={`hidden sm:inline tabular ${ctxPct >= 0.75 ? 'text-amber-400' : ''}`} title="Current context window usage">{ctxText}</span>}
          <button onClick={() => setSummaryOpen(v => !v)} title="Toggle summary"
            className="pressable p-1 rounded-md hover:bg-[var(--bg-hover)]"><PanelRight size={15}/></button>
          <button
            onClick={() => setShowTps((v) => !v)}
            className="pressable px-1.5 py-0.5 rounded bg-[var(--bg-card)] text-[var(--text-muted)] hover:bg-[var(--bg-hover)]"
            title="Click to toggle tokens/sec display"
          >
            {showTps ? (telemetry?.last_tok_per_s != null ? `${telemetry.last_tok_per_s} t/s` : '— t/s') : 't/s off'}
          </button>
          <button
            onClick={() => {
              setSettingsTab('general');
              setSettingsOpen(true);
            }}
            className="pressable p-1 rounded-md hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
            title="Settings (Models, Plugins, MCP)"
          >
            <Settings className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={() => setThemeMode((m) => (m === 'dark' ? 'light' : 'dark'))}
            className="pressable p-1 rounded-md hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
            title="Toggle theme"
          >
            {dark ? <Sun className="w-3.5 h-3.5" /> : <Moon className="w-3.5 h-3.5" />}
          </button>
        </div>
      </header>

      <div className="flex-1 flex min-h-0 overflow-hidden">
        {railOpen && (
          <LeftRail
            sessions={sessions}
            activeSessionId={sessionId}
            files={files}
            workspace={workspace}
            onSelectSession={loadSession}
            onNewSession={() => void newSession()}
            onDeleteSession={async (id) => {
              try {
                await api.deleteSession(id);
                await refreshSessions();
                if (id === sessionId) await newSession();
              } catch (e) { window.alert('Could not delete chat: ' + String(e)); }
            }}
            onOpenFile={openFileTab}
            onRefreshFiles={refreshFiles}
            onChangeFolder={async (p) => {
              if (tabs.some(t => t.draft !== undefined && t.draft !== t.content) &&
                !window.confirm('Discard unsaved editor changes and switch workspace?')) return;
              try { await api.setFolder(p); setTabs([]); setActiveTabId(null); await refreshFiles(); }
              catch (e) { window.alert('Could not change workspace: ' + String(e)); }
            }}
          />
        )}

        <main className="flex flex-col min-w-0 h-full flex-1">
          {telemetry?.model_mismatch && <div role="alert" className="px-4 py-2 text-xs text-amber-400">
            Server is running {telemetry.live_model}. Selected model is {telemetry.selected_model}. Open Models to switch.
          </div>}
          {engineError && <div role="alert" className="px-4 py-2 text-xs text-red-400 bg-[var(--bg-elevated)] whitespace-pre-wrap max-h-32 overflow-auto">Engine startup failed. {engineError}</div>}

          <div ref={transcriptRef} onScroll={e => {
            const el = e.currentTarget;
            followOutput.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
          }} className="flex-1 overflow-auto px-6 py-6 space-y-5">
            {!messages.length && (
              <div className="forge-welcome h-full flex flex-col items-center justify-center gap-5 pb-12">
                <div className="forge-emblem"><img src="/logo.svg" alt="Qwen4 Forge" className="w-10 h-10 rounded-xl" /></div>
                <div className="text-center">
                  <div className="forge-eyebrow">LOCAL CODING WORKSPACE</div>
                  <h1 className="forge-heading">What shall we build?</h1>
                  <p className="text-[var(--text-muted)] mt-2">Work with your model across code, files and previews.</p>
                </div>
                {!telemetry?.engine_online ? (
                  <div className="flex flex-col items-center gap-3">
                    <div className="text-[13px] text-[var(--text-muted)]">{startingEngine ? 'Loading model on :8079…' : 'Engine offline on :8079'}</div>
                    <div className="flex items-center gap-2 text-[12px]">
                      <select
                        value={ctxPreset}
                        onChange={(e) => setCtxPreset(Number(e.target.value))}
                        className="px-2.5 py-1.5 rounded-lg border bg-[var(--bg-elevated)] outline-none"
                        style={{ borderColor: 'var(--border-strong)' }}
                      >
                        <option value={16384}>16K context</option>
                        <option value={65536}>64K context</option>
                        <option value={131072}>128K context</option>
                      </select>
                      <label className="flex items-center gap-1.5 text-[var(--text-muted)] cursor-pointer px-2">
                        <input type="checkbox" checked={visionOn} readOnly />
                        Vision
                      </label>
                      <button
                        disabled={startingEngine}
                        onClick={async () => {
                          setStartingEngine(true);
                          setEngineError('');
                          try {
                            await api.engineStart(ctxPreset, visionOn);
                          } catch (e) {
                            setEngineError(String(e));
                            setStartingEngine(false);
                          }
                        }}
                        className="pressable px-3.5 py-1.5 rounded-lg text-[12px] font-medium"
                        style={{ background: 'var(--send-bg)', color: 'var(--send-fg)' }}
                      >
                        {startingEngine ? 'Starting...' : 'Start engine'}
                      </button>
                    </div>
                    {engineError && <pre className="max-w-xl max-h-48 overflow-auto whitespace-pre-wrap text-xs text-red-400">{engineError}</pre>}
                  </div>
                ) : (
                  <div className="text-[13px] text-[var(--text-dim)]">Qwen4 Forge ready</div>
                )}
                <div className="forge-suggestions">
                  {[
                    ['Explore code', 'Explore this workspace and explain its architecture.'],
                    ['Fix a bug', 'Inspect the workspace for bugs and fix the most important ones.'],
                    ['Review changes', 'Review the current git changes for bugs and risks.'],
                    ['Run tests', 'Identify and run the relevant project tests.'],
                  ].map(([label, instruction]) => <button key={label} onClick={() => setPrompt(instruction)}>
                    <span>{label}</span><span aria-hidden="true">↗</span>
                  </button>)}
                </div>
              </div>
            )}

            {messages.map((msg, msgIdx) => (
              <div key={msg.id} className="max-w-[740px] mx-auto">
                {msg.role === 'user' ? (
                  <div className="group flex flex-col items-end gap-1">
                    <div
                      className="px-3.5 py-2 rounded-2xl text-[13.5px] max-w-[82%] whitespace-pre-wrap leading-relaxed"
                      style={{ background: 'var(--bg-user)' }}
                    >
                      {msg.images?.length ? <div className="flex flex-wrap gap-2 mb-2">
                        {msg.images.map((src, i) => <img key={i} src={src} alt={`Attached image ${i + 1}`} className="max-w-48 max-h-40 rounded-lg object-contain" />)}
                      </div> : null}
                      <UserMessageText text={msg.content}/>
                    </div>
                    {!running && <div className="flex items-center gap-3 px-1 text-[11px] text-[var(--text-muted)]">
                      {isLiveSiteRequest(msg.content) && <button disabled={openingSite === msg.id}
                        onClick={async () => {
                          setOpeningSite(msg.id); setSiteNotice(null);
                          try {
                            const result = await api.visitSite(msg.content, sessionId);
                            openWebTab(result.url);
                            setSiteNotice({ id: msg.id, text: 'Opened in the browser pane.' });
                          } catch (e) { setSiteNotice({ id: msg.id, text: 'Could not open site: ' + String(e) }); }
                          finally { setOpeningSite(null); }
                        }} className="inline-flex items-center gap-1 text-[var(--accent)]">
                        <Globe size={12}/> {openingSite === msg.id ? 'Opening...' : 'Open live site'}
                      </button>}
                      <button onClick={() => { setEditingId(msg.id); setEditDraft(msg.content); setEditError(''); }}><Pencil size={12} className="inline"/> Edit</button>
                      <button onClick={() => void reloadMessage(msg)}><RotateCw size={12} className="inline"/> Reload</button>
                      <button onClick={() => deleteMsg(msg)}><Trash2 size={12} className="inline"/> Delete</button>
                    </div>}
                    {siteNotice?.id === msg.id && <div role="status" className="text-xs text-[var(--text-muted)]">{siteNotice.text}</div>}
                  </div>
                ) : (
                  <div>
                    {((msg.steps?.length ?? 0) > 0 || (running && msg.turn_id === liveTurnRef.current)) &&
                      <ThinkingTimeline steps={msg.steps ?? []} running={running && msg.turn_id === liveTurnRef.current}
                        lastActivity={lastActivityRef} engineProcessing={engineProcessing} />}
                    {msg.runStatus && msg.runStatus !== 'completed' &&
                      <div role="status" className="text-xs text-amber-400 mb-2">Turn {msg.runStatus}. Review the activity before retrying.</div>}
                    {running && msg.turn_id === liveTurnRef.current && !streamConnected &&
                      <div className="text-xs text-[var(--text-muted)]">Progress connection lost · reconnecting</div>}
                    {msg.content && <MarkdownText text={msg.content} />}
                    {!running && !msg.content && (msg.steps?.length ?? 0) > 0 &&
                      <div className="mt-2 text-xs text-[var(--text-muted)]">
                        No final reply was saved for this turn. Check the activity and workspace files.
                        <button className="ml-2 underline" onClick={async () => {
                          try {
                            const file = await api.readFile('index.html');
                            const tab: RightTab = { id: 'workspace-index-preview', kind: 'artifact', title: 'index.html', content: file.content };
                            setTabs(prev => [...prev.filter(t => t.id !== tab.id), tab]);
                            setActiveTabId(tab.id);
                          } catch { window.alert('No index.html found in the selected workspace.'); }
                        }}>Preview index.html</button>
                      </div>}

                    {msg.diffs && msg.diffs.length > 0 && (
                      <div className="mt-2.5 space-y-1">
                        {msg.diffs.map((d) => (
                          <div
                            key={`${d.turn_id}-${d.path}`}
                            className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg hover:bg-[var(--bg-hover)] text-[12px]"
                          >
                            <button
                              onClick={() => openDiffTab(d.path, d.diff, d.turn_id)}
                              className="pressable flex items-center gap-2 min-w-0 text-left"
                            >
                              <FileDiff className="w-3.5 h-3.5 shrink-0 text-[var(--text-dim)]" />
                              <span className="truncate font-mono text-[var(--text)]">{d.path}</span>
                              <span className="font-mono tabular" style={{ color: 'var(--success)' }}>+{d.added}</span>
                              <span className="font-mono tabular" style={{ color: 'var(--danger)' }}>-{d.removed}</span>
                            </button>
                            <button
                              onClick={async () => {
                                await api.revertFile(sessionId, d.turn_id, d.path);
                                refreshFiles();
                              }}
                              className="pressable flex items-center gap-1 px-1.5 py-0.5 rounded text-[11px] text-[var(--text-dim)] hover:text-[var(--text)]"
                            >
                              <RotateCcw className="w-3 h-3" /> Revert
                            </button>
                          </div>
                        ))}
                      </div>
                    )}

                    {msg.artifacts && msg.artifacts.length > 0 && (
                      <div className="mt-3 flex flex-wrap gap-2">
                        {msg.artifacts.map((art) => (
                          <button
                            key={art.id}
                            onClick={() => openArtifactTab(art.id)}
                            className="pressable flex items-center gap-2.5 px-3 py-2 rounded-xl border text-left hover:bg-[var(--bg-hover)]"
                            style={{ borderColor: 'var(--border-strong)', background: 'var(--bg-card)' }}
                          >
                            <Sparkles className="w-4 h-4 shrink-0" style={{ color: 'var(--accent)' }} />
                            <div className="min-w-0">
                              <div className="text-[12px] font-medium truncate">{art.title}</div>
                              <div className="text-[10.5px] text-[var(--text-dim)]">{art.kind === 'glb' ? '3D model preview' : 'HTML preview'}</div>
                            </div>
                          </button>
                        ))}
                      </div>
                    )}

                    <div className="mt-2 flex items-center gap-3 text-[11px] text-[var(--text-dim)] tabular">
                      {showTps && msg.tok_per_s ? <span>{msg.tok_per_s} t/s</span> : null}
                      {!running && (
                        <>
                          <button onClick={() => { setEditingId(msg.id); setEditDraft(msg.content); setEditError(''); }}>
                            <Pencil className="w-3 h-3 inline"/> Edit
                          </button>
                          <button
                            onClick={() => retryTurn(msgIdx)}
                            className="pressable inline-flex items-center gap-1 hover:text-[var(--text)]"
                            title="Retry this turn"
                          >
                            <RotateCw className="w-3 h-3" /> Reload
                          </button>
                          <button
                            onClick={() => deleteMsg(msg)}
                            className="pressable inline-flex items-center gap-1 hover:text-[var(--danger)]"
                            title="Delete message"
                          >
                            <Trash2 className="w-3 h-3" /> Delete
                          </button>
                        </>
                      )}
                      {msg.turn_id && msg.diffs && msg.diffs.length > 0 && (
                        <button
                          onClick={async () => {
                            await api.undoTurn(sessionId, msg.turn_id!);
                            refreshFiles();
                          }}
                          className="pressable inline-flex items-center gap-1 hover:text-[var(--text)]"
                        >
                          <RotateCcw className="w-3 h-3" /> Undo turn
                        </button>
                      )}
                    </div>
                  </div>
                )}
                {editingId === msg.id && <div className="mt-2 p-3 border rounded-lg" style={{ borderColor: 'var(--border)' }}>
                  <textarea className="w-full min-h-32 bg-[var(--bg-card)] p-2 rounded" value={editDraft}
                    onChange={e => setEditDraft(e.target.value)} aria-label="Edit message"/>
                  <div className="flex gap-3 mt-2 text-xs">
                    <button onClick={async () => {
                      if (!/^\d+$/.test(msg.id)) { setEditError('Message is not yet saved. Reload the chat and try again.'); return; }
                      try {
                        await api.editMessage(sessionId, msg.id, editDraft);
                        setMessages(prev => prev.map(m => m.id === msg.id ? { ...m, content: editDraft } : m));
                        setEditingId(null);
                      } catch (e) { setEditError(String(e)); }
                    }}>Save</button>
                    <button onClick={() => setEditingId(null)}>Cancel</button>
                  </div>
                  {editError && <div className="text-xs text-red-400">{editError}</div>}
                </div>}
              </div>
            ))}
            <div ref={endRef} />
          </div>

          {approval && (
            <div
              className="mx-6 mb-2 p-3 rounded-xl border flex flex-col gap-2 max-w-[740px] self-center w-[calc(100%-3rem)]"
              style={{
                borderColor: approval.reason.startsWith('Safety floor') ? 'var(--danger)' : 'var(--warn)',
                background: 'var(--bg-elevated)',
              }}
            >
              <div className="flex items-center gap-2 text-[12px] font-medium">
                {approval.reason.startsWith('Safety floor') ? (
                  <ShieldAlert className="w-4 h-4 text-[var(--danger)]" />
                ) : (
                  <AlertTriangle className="w-4 h-4 text-[var(--warn)]" />
                )}
                <span>{approval.reason}</span>
              </div>
              <pre className="text-[11px] font-mono px-2.5 py-1.5 rounded-lg overflow-auto max-h-24" style={{ background: 'var(--bg)', color: 'var(--text-muted)' }}>
                {approval.tool_name}: {JSON.stringify(approval.args, null, 2)}
              </pre>
              <div className="flex items-center gap-2 text-[12px]">
                <button
                  onClick={async () => {
                    await api.approve(approval.approval_id, 'allow_once');
                    setApproval(null);
                  }}
                  className="pressable inline-flex items-center gap-1 px-2.5 py-1 rounded-lg font-medium"
                  style={{ background: 'var(--send-bg)', color: 'var(--send-fg)' }}
                >
                  <Check className="w-3.5 h-3.5" /> Allow once
                </button>
                {!approval.reason.startsWith('Safety floor') && (
                  <button
                    onClick={async () => {
                      await api.approve(approval.approval_id, 'allow_session');
                      setApproval(null);
                    }}
                    className="pressable px-2.5 py-1 rounded-lg border hover:bg-[var(--bg-hover)]"
                    style={{ borderColor: 'var(--border-strong)' }}
                  >
                    Allow for session
                  </button>
                )}
                <button
                  onClick={async () => {
                    await api.approve(approval.approval_id, 'deny');
                    setApproval(null);
                  }}
                  className="pressable px-2.5 py-1 rounded-lg text-[var(--danger)] hover:bg-[var(--bg-hover)]"
                >
                  Deny
                </button>
              </div>
            </div>
          )}

          {/* Minimal Codex/Claude Code composer */}
          <div className="px-6 pb-4 pt-1 shrink-0">
            <div
              className="max-w-[740px] mx-auto rounded-2xl border p-2.5 relative"
              style={{ borderColor: 'var(--border-strong)', background: 'var(--bg-card)' }}
            >
              {slashQuery !== null && slashItems.length > 0 && (
                <div
                  className="absolute left-2 bottom-full mb-1.5 w-[26rem] max-w-[calc(100%-1rem)] max-h-64 overflow-auto rounded-xl border p-1 shadow-xl z-20"
                  style={{ borderColor: 'var(--border-strong)', background: 'var(--bg-elevated)' }}
                >
                  <div className="px-2 py-1 text-[10px] uppercase tracking-wider text-[var(--text-dim)] flex justify-between">
                    <span>Skills & Commands</span>
                    <span>{plugins.length} loaded</span>
                  </div>
                  {slashItems.map((item) => (
                    <button
                      key={`${item.source ?? 's'}-${item.name}`}
                      onClick={async () => {
                        if (item.name === 'new' && prompt.trim() === `/new`) {
                          const s = await api.createSession();
                          await refreshSessions();
                          setSessionId(s.id);
                          setMessages([]);
                          setPrompt('');
                          setPastes([]);
                        } else if (item.name === 'clear' && prompt.trim() === `/clear`) {
                          setMessages([]);
                          setPrompt('');
                          setPastes([]);
                        } else {
                          setPrompt((p) => p.replace(/(^|\s)\/[a-zA-Z0-9_-]*$/, `$1/${item.name} `));
                        }
                      }}
                      className="pressable w-full text-left px-2.5 py-1.5 rounded-lg hover:bg-[var(--bg-hover)] flex items-center justify-between gap-2"
                    >
                      <span className="text-[12px] font-mono text-[var(--text)] shrink-0">/{item.name}</span>
                      <span className="text-[11px] text-[var(--text-dim)] truncate flex-1">{item.description || 'skill'}</span>
                      <span
                        className="text-[9.5px] px-1.5 py-0.5 rounded shrink-0"
                        style={{ background: 'var(--bg-active)', color: item.source === 'antigravity' ? 'var(--accent)' : 'var(--text-dim)' }}
                      >
                        {item.source === 'antigravity' ? 'skill' : item.source ?? 'plugin'}
                      </span>
                    </button>
                  ))}
                </div>
              )}

              {atOpen && fileSuggestions.length > 0 && (
                <div
                  className="absolute left-2 bottom-full mb-1.5 w-72 max-h-52 overflow-auto rounded-xl border p-1 shadow-xl z-20"
                  style={{ borderColor: 'var(--border-strong)', background: 'var(--bg-elevated)' }}
                >
                  {fileSuggestions.map((f) => (
                    <button
                      key={f.path}
                      onClick={() => {
                        setPrompt((p) => `${p}${p.endsWith(' ') || !p ? '' : ' '}@${f.path} `);
                        setAtOpen(false);
                      }}
                      className="pressable w-full text-left px-2.5 py-1.5 rounded-lg text-[11.5px] font-mono truncate hover:bg-[var(--bg-hover)]"
                    >
                      {f.path}
                    </button>
                  ))}
                </div>
              )}

              {pastes.length > 0 && <div className="flex flex-wrap gap-2 px-2 py-1">
                {pastes.map((p, i) => <div key={p.id} className="rounded-lg border px-2 py-1 text-xs"
                  style={{ borderColor: 'var(--border)', background: 'var(--bg-card)' }}>
                  <button onClick={() => setExpandedPaste(expandedPaste === p.id ? null : p.id)}>
                    {p.name || `Pasted text ${i + 1}`} · {p.text.length.toLocaleString()} chars
                  </button>
                  <button className="ml-2" title="Remove pasted text" onClick={() => setPastes(v => v.filter(x => x.id !== p.id))}>×</button>
                  {expandedPaste === p.id && <pre className="max-h-40 overflow-auto whitespace-pre-wrap mt-2">{p.text}</pre>}
                </div>)}
              </div>}
              {images.length > 0 && <div className="flex flex-wrap gap-2 p-2">
                {images.map(img => <div key={img.id} className="relative">
                  <img src={img.data} alt={img.name} className="w-16 h-16 object-cover rounded-lg" />
                  <button title="Remove image" onClick={() => setImages(v => v.filter(x => x.id !== img.id))}
                    className="absolute -top-1 -right-1 rounded-full bg-[var(--bg-card)] px-1.5 text-xs border">x</button>
                </div>)}
              </div>}
              {imageError && <div role="alert" className="px-2 text-xs text-red-400">{imageError}</div>}
              {extracting && <div className="px-2 text-xs">Extracting PDF text…</div>}
              <input ref={imageInput} type="file" accept="image/png,image/jpeg,image/webp,application/pdf,.pdf" multiple hidden
                onChange={e => { void addImages(Array.from(e.target.files ?? [])); e.target.value = ''; }} />
              <textarea
                rows={2}
                onPaste={e => {
                  const files = Array.from(e.clipboardData.items).filter(i => i.kind === 'file' && i.type.startsWith('image/'))
                    .map(i => i.getAsFile()).filter((f): f is File => !!f);
                  if (files.length) { e.preventDefault(); void addImages(files); return; }
                  const text = e.clipboardData.getData('text/plain');
                  if (text.length >= 3000) {
                    e.preventDefault();
                    setPastes(v => [...v, { id: Date.now() + Math.random(), text }]);
                  }
                }}
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
                    e.preventDefault();
                    send();
                  }
                }}
                placeholder="Work with Qwen4…"
                className="w-full resize-none bg-transparent outline-none text-[13.5px] px-1 placeholder:text-[var(--text-dim)]"
              />

              <div className="flex items-center justify-between gap-2 pt-1.5">
                <div className="flex items-center gap-1 text-[11.5px]">
                  <select
                    value={permMode}
                    onChange={(e) => setPermMode(e.target.value as PermissionMode)}
                    className="px-2 py-1 rounded-md bg-transparent hover:bg-[var(--bg-hover)] text-[var(--text-muted)] outline-none cursor-pointer"
                  >
                    <option value="ask">Ask</option>
                    <option value="auto_edit">Auto accept edits</option>
                    <option value="full_auto">Full auto</option>
                  </select>

                  <button onClick={() => imageInput.current?.click()} title="Attach images or PDFs" aria-label="Attach images or PDFs"
                    className="pressable p-1 rounded-md hover:bg-[var(--bg-hover)] text-[var(--text-muted)]">
                    <Paperclip className="w-3.5 h-3.5" />
                  </button>
                  <button
                    onClick={() => setAtOpen((v) => !v)}
                    className="pressable p-1 rounded-md hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
                    title="Attach file"
                  >
                    <AtSign className="w-3.5 h-3.5" />
                  </button>

                  <span title="Web search is always enabled"
                    className="inline-flex items-center gap-1 px-2 py-1 rounded-md text-[var(--accent)] bg-[var(--accent-soft)] whitespace-nowrap shrink-0">
                    <Globe className="w-3.5 h-3.5 shrink-0" /> Search on
                  </span>

                  <button
                    onClick={() => setToolsEnabled((v) => !v)}
                    className={`pressable inline-flex items-center gap-1 px-2 py-1 rounded-md whitespace-nowrap shrink-0 ${
                      toolsEnabled ? 'text-[var(--text)] bg-[var(--bg-active)]' : 'text-[var(--text-dim)] hover:bg-[var(--bg-hover)]'
                    }`}
                  >
                    <Wrench className="w-3.5 h-3.5 shrink-0" /> Tools
                  </button>
                </div>

                {running ? (
                  <button
                    onClick={() => api.cancel(sessionId)}
                    className="pressable w-7 h-7 rounded-full flex items-center justify-center bg-[var(--danger)] text-[#111]"
                    title="Stop"
                  >
                    <Square className="w-3 h-3 fill-current" />
                  </button>
                ) : (
                  <button
                    onClick={send}
                    disabled={extracting || (!prompt.trim() && !pastes.length && !images.length)}
                    className="pressable w-7 h-7 rounded-full flex items-center justify-center disabled:opacity-25"
                    style={{ background: 'var(--send-bg)', color: 'var(--send-fg)' }}
                    title="Send"
                  >
                    <ArrowUp className="w-4 h-4" />
                  </button>
                )}
              </div>
            </div>
          </div>
        </main>

        {summaryOpen && <SummaryPanel sessionId={sessionId} messages={messages} running={running}
          onFile={path => { void openFileTab(path); }} onClose={() => setSummaryOpen(false)} />}
        {tabs.length > 0 && (
          <>
            <div
              onPointerDown={(e) => {
                e.currentTarget.setPointerCapture(e.pointerId);
                const onMove = (ev: PointerEvent) => {
                  const pct = ((window.innerWidth - ev.clientX) / window.innerWidth) * 100;
                  setSplitPct(Math.max(25, Math.min(68, pct)));
                };
                const onUp = () => {
                  window.removeEventListener('pointermove', onMove);
                  window.removeEventListener('pointerup', onUp);
                };
                window.addEventListener('pointermove', onMove);
                window.addEventListener('pointerup', onUp);
              }}
              className="w-1 cursor-col-resize hover:bg-[var(--accent)] transition-colors shrink-0"
            />
            <div className="h-full min-w-0 shrink-0" style={{ width: `${splitPct}%` }}>
              <RightPane
                tabs={tabs}
                activeId={activeTabId}
                dark={dark}
                onSelect={setActiveTabId}
                onDraft={(id, text) => setTabs(prev => prev.map(t => t.id === id ? { ...t, draft: text } : t))}
                onSave={async (id, text) => {
                  const tab = tabs.find(t => t.id === id);
                  if (!tab?.path) throw new Error('File is unavailable.');
                  await api.saveFile(tab.path, text, tab.content);
                  setTabs(prev => prev.map(t => t.id === id ? { ...t, content: text, draft: t.draft === text ? undefined : t.draft } : t));
                  void refreshFiles();
                }}
                onClose={(id) => {
                  const tab = tabs.find(t => t.id === id);
                  if (tab?.draft !== undefined && tab.draft !== tab.content &&
                    !window.confirm('Discard unsaved changes to this file?')) return;
                  setTabs((prev) => {
                    const next = prev.filter((t) => t.id !== id);
                    if (activeTabId === id) setActiveTabId(next[next.length - 1]?.id ?? null);
                    return next;
                  });
                }}
              />
            </div>
          </>
        )}
      </div>
      <SettingsModal
        open={settingsOpen}
        initialTab={settingsTab}
        themeMode={themeMode}
        showTps={showTps}
        onThemeChange={setThemeMode}
        onShowTpsChange={setShowTps}
        onClose={() => setSettingsOpen(false)}
        onModelSwitched={() => {
          refreshTelemetry();
        }}
      />
    </div>
  );
}
