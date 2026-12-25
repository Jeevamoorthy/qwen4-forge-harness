import { useCallback, useEffect, useRef, useState } from 'react';
import { Send } from 'lucide-react';
import { api } from '../lib/api';
import {
  computeLogicalBounds,
  isTauriRuntime,
  tauriInvoke,
  useNativeBrowserBounds,
  type NativeBrowserTab,
} from '../hooks/useNativeBrowser';
import { BrowserToolbar } from './BrowserToolbar';

type Frame = Awaited<ReturnType<typeof api.browserPane>>;
type Action = Record<string, unknown>;

export function BrowserPane({ tabId, initialUrl }: { tabId?: string; initialUrl: string }) {
  const nativeMode = isTauriRuntime();
  if (nativeMode) {
    return <NativeBrowserPane tabId={tabId} initialUrl={initialUrl} />;
  }
  return <StreamBrowserPane initialUrl={initialUrl} />;
}

/**
 * Native WebView2 child browser pane (Tauri v2).
 * Zero headless Chromium, zero Playwright, zero JPEG canvas streaming.
 */
function NativeBrowserPane({ tabId: initialTabId, initialUrl }: { tabId?: string; initialUrl: string }) {
  const hostRef = useRef<HTMLDivElement>(null);
  const [nativeTabId, setNativeTabId] = useState<string | null>(initialTabId ?? null);
  const [address, setAddress] = useState(initialUrl);
  const [status, setStatus] = useState<'loading' | 'ready' | 'error'>('loading');
  const [error, setError] = useState('');

  useNativeBrowserBounds(hostRef, nativeTabId, true);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const bounds = computeLogicalBounds(hostRef.current);
        const tab = await tauriInvoke<NativeBrowserTab>(
          initialTabId ? 'browser_tab_focus' : 'browser_tab_open',
          initialTabId
            ? { tabId: initialTabId, bounds }
            : { url: initialUrl, bounds, reuseExisting: true }
        );
        if (!cancelled) {
          setNativeTabId(tab.id);
          setAddress(tab.url || initialUrl);
          setStatus(tab.loading ? 'loading' : 'ready');
          // Re-sync bounds one frame later once layout finishes.
          requestAnimationFrame(() => {
            if (!cancelled && hostRef.current) {
              const nextBounds = computeLogicalBounds(hostRef.current);
              void tauriInvoke('browser_tab_set_bounds', { tabId: tab.id, bounds: nextBounds }).catch(() => {});
            }
          });
        }
      } catch (e) {
        if (!cancelled) {
          setError(String(e));
          setStatus('error');
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [initialTabId, initialUrl]);

  // Adopt an RPC-opened tab only once when props change (no tight polling loop).
  useEffect(() => {
    if (initialTabId && initialTabId !== nativeTabId) {
      setNativeTabId(initialTabId);
    }
  }, [initialTabId, nativeTabId]);

  // Listen for push nav events from manager.rs (zero polling bloat).
  useEffect(() => {
    if (!nativeTabId) return;
    const listen = (window as unknown as {
      __TAURI_INTERNALS__?: {
        listen?: (event: string, cb: (e: { payload?: { tab_id?: string; url?: string; loading?: boolean } }) => void) => Promise<() => void>;
      };
    }).__TAURI_INTERNALS__?.listen;
    if (!listen) return;
    let unlisten: (() => void) | undefined;
    void listen('forge-browser-nav', (ev) => {
      const p = ev?.payload;
      if (!p || p.tab_id !== nativeTabId) return;
      setStatus(p.loading ? 'loading' : 'ready');
      if (p.url && p.url !== 'about:blank') setAddress(p.url);
    }).then((fn) => { unlisten = fn; }).catch(() => {});
    return () => { unlisten?.(); };
  }, [nativeTabId]);

  const navigate = useCallback(async (url: string) => {
    if (!nativeTabId) return;
    setError('');
    setStatus('loading');
    try {
      const tab = await tauriInvoke<NativeBrowserTab>('browser_tab_navigate', { tabId: nativeTabId, url });
      setAddress(tab.url);
    } catch (e) {
      setError(String(e));
      setStatus('error');
    }
  }, [nativeTabId]);

  const navAction = useCallback(async (action: 'back' | 'forward' | 'reload') => {
    if (!nativeTabId) return;
    setError('');
    try {
      await tauriInvoke('browser_tab_nav', { tabId: nativeTabId, action });
    } catch (e) {
      setError(String(e));
    }
  }, [nativeTabId]);

  return (
    <div className="h-full min-h-0 flex flex-col" style={{ background: 'var(--bg)' }}>
      <BrowserToolbar
        address={address}
        onAddressChange={setAddress}
        onSubmit={() => void navigate(address)}
        onBack={() => void navAction('back')}
        onForward={() => void navAction('forward')}
        onReload={() => void navAction('reload')}
        badgeLabel="NATIVE"
        badgeActive={status !== 'error'}
        externalUrl={address}
      />
      {error && <div role="alert" className="px-3 py-2 text-xs text-red-400 shrink-0">{error}</div>}
      <div ref={hostRef} className="flex-1 min-h-0 relative overflow-hidden bg-white/5">
        {!nativeTabId && !error && (
          <div className="absolute inset-0 flex items-center justify-center p-4 text-sm text-[var(--text-muted)] pointer-events-none">
            Opening native WebView2 tab...
          </div>
        )}
      </div>
      <div className="px-2 py-1 text-[10px] text-[var(--text-muted)] border-t shrink-0 flex items-center gap-1.5" style={{ borderColor: 'var(--border)' }}>
        <span className={`inline-block w-1.5 h-1.5 rounded-full ${status === 'error' ? 'bg-red-400' : 'bg-emerald-400'}`} />
        <span>Native WebView2 · {status === 'loading' ? 'Loading' : status === 'error' ? 'Error' : 'Persistent session active'}</span>
      </div>
    </div>
  );
}

/**
 * Fallback streaming browser pane when running outside Tauri (e.g. plain browser window).
 */
function StreamBrowserPane({ initialUrl }: { initialUrl: string }) {
  const [frame, setFrame] = useState<Frame | null>(null);
  const [address, setAddress] = useState(initialUrl);
  const [text, setText] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [agentPulse, setAgentPulse] = useState('');
  const [liveMode, setLiveMode] = useState(false);
  const [fps, setFps] = useState(0);
  const googleSignIn = (() => {
    try { return new URL(frame?.url ?? '').hostname === 'accounts.google.com'; }
    catch { return false; }
  })();
  const surface = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const keyboard = useRef<HTMLTextAreaElement>(null);
  const password = useRef<HTMLInputElement>(null);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const alive = useRef(true);
  const dimensions = useRef({ width: 1100, height: 780 });
  const wheel = useRef({ delta: 0, x: 0, y: 0, pending: false });
  const start = useRef<{ x: number; y: number } | null>(null);
  const typing = useRef({ text: '', timer: undefined as ReturnType<typeof setTimeout> | undefined });
  const frameCount = useRef(0);
  const drawing = useRef(false);
  const pendingBitmap = useRef<string | null>(null);

  const paintBase64 = useCallback(async (base64: string) => {
    pendingBitmap.current = base64;
    if (drawing.current || !canvas.current || !alive.current) return;
    drawing.current = true;
    try {
      while (pendingBitmap.current && alive.current && canvas.current) {
        const b64 = pendingBitmap.current;
        pendingBitmap.current = null;
        const bin = atob(b64);
        const bytes = new Uint8Array(bin.length);
        for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
        const blob = new Blob([bytes], { type: 'image/jpeg' });
        const bmp = await createImageBitmap(blob);
        const c = canvas.current;
        if (c && alive.current) {
          if (c.width !== bmp.width || c.height !== bmp.height) {
            c.width = bmp.width;
            c.height = bmp.height;
          }
          const ctx = c.getContext('2d');
          ctx?.drawImage(bmp, 0, 0);
          frameCount.current += 1;
        }
        bmp.close();
      }
    } catch {
      // Ignore transient decode failures during rapid navigation.
    } finally {
      drawing.current = false;
    }
  }, []);

  const run = useCallback((action: Action) => {
    const task = queue.current.catch(() => {}).then(async () => {
      if (!alive.current) return null;
      setBusy(true);
      setError('');
      try {
        const next = await api.browserPane(action);
        if (alive.current) {
          setFrame(next);
          if (next.image) void paintBase64(next.image);
          if (next.url && action.action !== 'resize') setAddress(next.url);
        }
        return next;
      } catch (e) {
        if (alive.current) setError(String(e));
        return null;
      } finally { if (alive.current) setBusy(false); }
    });
    queue.current = task;
    return task;
  }, [paintBase64]);

  useEffect(() => {
    let es: EventSource | null = null;
    try {
      es = new EventSource('/api/browser/stream');
      es.onopen = () => { if (alive.current) setLiveMode(true); };
      es.onmessage = (ev) => {
        if (!alive.current || !ev.data) return;
        try {
          const msg = JSON.parse(ev.data) as { type?: string; image?: string; url?: string; viewport?: { width: number; height: number } };
          if (msg.type === 'frame' && msg.image) {
            setLiveMode(true);
            void paintBase64(msg.image);
            setFrame((prev) => ({
              ...(prev ?? { url: msg.url ?? '', title: '', viewport: msg.viewport ?? dimensions.current, status: 'ready' }),
              url: msg.url ?? prev?.url ?? '',
              viewport: msg.viewport ?? prev?.viewport ?? dimensions.current,
              status: prev?.status ?? 'ready',
            }));
          }
        } catch {}
      };
      es.onerror = () => { if (alive.current) setLiveMode(false); };
    } catch { setLiveMode(false); }
    const meter = setInterval(() => {
      if (!alive.current) return;
      setFps(frameCount.current);
      frameCount.current = 0;
    }, 1000);
    return () => { es?.close(); clearInterval(meter); };
  }, [paintBase64]);

  useEffect(() => {
    if (liveMode) return;
    const interval = frame?.status === 'loading' ? 500 : 1200;
    const timer = setTimeout(() => {
      if (alive.current && !busy && !start.current && !wheel.current.pending) {
        void run({ action: 'frame' });
      }
    }, interval);
    return () => clearTimeout(timer);
  }, [liveMode, frame, busy, run]);

  useEffect(() => {
    let clearTimer: ReturnType<typeof setTimeout> | undefined;
    const onRefresh = (e: Event) => {
      if (!alive.current) return;
      const tool = String((e as CustomEvent<{ tool?: string }>).detail?.tool ?? 'browser');
      setAgentPulse(tool.replace('browser_', ''));
      if (!liveMode) void run({ action: 'frame' });
      clearTimeout(clearTimer);
      clearTimer = setTimeout(() => { if (alive.current) setAgentPulse(''); }, 2200);
    };
    window.addEventListener('forge-browser-refresh', onRefresh);
    return () => { window.removeEventListener('forge-browser-refresh', onRefresh); clearTimeout(clearTimer); };
  }, [liveMode, run]);

  useEffect(() => {
    alive.current = true;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout>;
    const observer = new ResizeObserver(entries => {
      const r = entries[0].contentRect;
      const width = Math.max(320, Math.min(2000, Math.round(r.width)));
      const height = Math.max(240, Math.min(1600, Math.round(r.height)));
      if (!r.width || !r.height || (dimensions.current.width === width && dimensions.current.height === height)) return;
      dimensions.current = { width, height };
      clearTimeout(timer);
      timer = setTimeout(() => { void run({ action: 'resize', width, height }); }, 180);
    });
    if (surface.current) observer.observe(surface.current);
    void (async () => {
      const current = await run({ action: 'frame' });
      if (cancelled) return;
      if (!current?.url || current.url === 'about:blank') await run({ action: 'open', url: initialUrl });
      if (!cancelled) await run({ action: 'resize', ...dimensions.current });
    })();
    return () => { cancelled = true; alive.current = false; observer.disconnect(); clearTimeout(timer); };
  }, [initialUrl, run]);

  const coords = (x: number, y: number) => {
    const r = surface.current!.getBoundingClientRect();
    const v = frame?.viewport ?? dimensions.current;
    return {
      x: Math.max(0, Math.min(v.width - 1, (x - r.left) * v.width / r.width)),
      y: Math.max(0, Math.min(v.height - 1, (y - r.top) * v.height / r.height)),
    };
  };

  const focusKeyboard = (next: Frame | null) => {
    if (next?.focus === 'password') password.current?.focus();
    else keyboard.current?.focus({ preventScroll: true });
  };

  const flushTyping = () => {
    const t = typing.current;
    clearTimeout(t.timer);
    const value = t.text;
    t.text = '';
    if (value) void run({ action: 'type', text: value });
  };

  const sendText = async (enter: boolean) => {
    const value = text;
    setText('');
    if (value) await run({ action: 'type', text: value });
    if (enter) await run({ action: 'key', key: 'Enter' });
  };

  return (
    <div className="h-full min-h-0 flex flex-col" style={{ background: 'var(--bg)' }}>
      <BrowserToolbar
        address={address}
        onAddressChange={setAddress}
        onSubmit={() => void run({ action: 'open', url: address })}
        onBack={() => void run({ action: 'back' })}
        onForward={() => void run({ action: 'forward' })}
        onReload={() => void run({ action: 'reload' })}
        badgeLabel={liveMode ? `LIVE${fps ? ` · ${fps}fps` : ''}` : 'SYNC'}
        badgeActive={liveMode}
        externalUrl={frame?.url}
      />
      {error && <div role="alert" className="px-3 py-2 text-xs text-red-400 shrink-0">{error}</div>}
      {googleSignIn && <div role="status" className="px-3 py-2 text-xs shrink-0 border-b" style={{ borderColor: 'var(--border)' }}>
        Google may block sign-in in this fallback browser. Open Forge as a Tauri desktop app for native WebView2 sign-in.
        <div className="flex gap-3 mt-2">
          <button className="text-[var(--accent)]" onClick={() => void run({ action: 'open', url: initialUrl })}>Return to site</button>
          <button className="text-[var(--accent)]" onClick={() => void api.openUrl(initialUrl).catch(e => setError(String(e)))}>Open in regular browser ↗</button>
        </div>
      </div>}
      {frame?.focus === 'password' && <form className="flex gap-1 p-2 border-b shrink-0" onSubmit={e => { e.preventDefault(); void sendText(true); }}>
        <input ref={password} type="password" autoComplete="off" placeholder="Enter password"
          value={text} onChange={e => setText(e.target.value)} className="flex-1 min-w-0 rounded border px-2 py-1 text-xs bg-[var(--bg-card)]"/>
        <button type="button" onClick={() => void sendText(false)} className="px-2 text-xs">Insert</button>
        <button title="Insert and press Enter" type="submit" className="px-2"><Send size={14}/></button>
      </form>}
      <div ref={surface} className="flex-1 min-h-0 relative overflow-hidden">
        <canvas
          ref={canvas}
          className="absolute inset-0 w-full h-full select-none cursor-default block"
          onPointerDown={e => { if (e.button !== 0) return; start.current = coords(e.clientX, e.clientY); e.currentTarget.setPointerCapture(e.pointerId); }}
          onPointerUp={e => {
            if (!start.current) return;
            const from = start.current; start.current = null;
            const to = coords(e.clientX, e.clientY);
            const action = Math.hypot(to.x - from.x, to.y - from.y) > 5
              ? { action: 'drag', ...from, endX: to.x, endY: to.y } : { action: 'point', ...to };
            void run(action).then(next => { focusKeyboard(next); });
          }}
          onPointerCancel={() => { start.current = null; }}
          onWheel={e => {
            const p = coords(e.clientX, e.clientY);
            const w = wheel.current;
            w.delta += e.deltaY * (e.deltaMode === 1 ? 16 : 1); w.x = p.x; w.y = p.y;
            if (!w.pending) {
              w.pending = true;
              setTimeout(async () => {
                while (w.delta && alive.current) {
                  const delta = w.delta; w.delta = 0;
                  await run({ action: 'scroll', x: w.x, y: w.y, delta });
                }
                w.pending = false;
              }, 16);
            }
          }}
        />
        {!frame && (
          <div className="absolute inset-0 flex items-center justify-center p-4 text-sm text-[var(--text-muted)] pointer-events-none">
            {busy ? 'Opening live browser...' : 'Browser is ready to open a page.'}
          </div>
        )}
        <textarea ref={keyboard} aria-label="Type into browser page" tabIndex={-1} autoComplete="off"
          className="absolute bottom-0 left-0 w-px h-px opacity-0 pointer-events-none"
          value="" onChange={e => {
            const t = typing.current;
            t.text += e.target.value;
            clearTimeout(t.timer);
            t.timer = setTimeout(flushTyping, 80);
          }}
          onKeyDown={e => {
            const key = e.ctrlKey && e.key.toLowerCase() === 'a' ? 'Control+A' : e.shiftKey && e.key === 'Tab' ? 'Shift+Tab' : e.key;
            if (['Enter', 'Tab', 'Shift+Tab', 'Backspace', 'Delete', 'Escape', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Control+A'].includes(key)) {
              e.preventDefault(); flushTyping(); void run({ action: 'key', key });
            }
          }}/>
      </div>
      <div className="px-2 py-1 text-[10px] text-[var(--text-muted)] border-t shrink-0 flex items-center gap-1.5" style={{ borderColor: 'var(--border)' }}>
        {(liveMode || agentPulse) && <span className="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse" />}
        <span>{liveMode ? 'Live stream active' : 'In-app browser'} {agentPulse ? `· ${agentPulse}` : frame?.status === 'loading' ? '· Loading' : frame?.status === 'blocked' ? '· Site reports a block' : busy ? '· Updating' : '· Click or scroll directly'}</span>
      </div>
    </div>
  );
}
