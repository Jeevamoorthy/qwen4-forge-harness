import { useEffect, useRef } from 'react';

export interface NativeTabBounds {
  x: number;
  y: number;
  width: number;
  height: number;
  scale_factor: number;
}

export interface NativeBrowserTab {
  id: string;
  webview_label: string;
  url: string;
  title: string;
  active: boolean;
  loading: boolean;
  generation: number;
  instantiated: boolean;
}

type TauriInvoke = <T = unknown>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export function tauriInvoke<T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const internals = (window as unknown as { __TAURI_INTERNALS__?: { invoke?: TauriInvoke } }).__TAURI_INTERNALS__;
  if (!internals?.invoke) {
    return Promise.reject(new Error('Tauri runtime unavailable.'));
  }
  return internals.invoke<T>(cmd, args);
}

export function computeLogicalBounds(el: HTMLElement | null): NativeTabBounds {
  if (!el) return { x: 0, y: 0, width: 0, height: 0, scale_factor: window.devicePixelRatio || 1 };
  const rect = el.getBoundingClientRect();
  return {
    x: Math.max(0, Math.round(rect.left)),
    y: Math.max(0, Math.round(rect.top)),
    width: Math.max(0, Math.round(rect.width)),
    height: Math.max(0, Math.round(rect.height)),
    scale_factor: window.devicePixelRatio || 1,
  };
}

export async function hideAllNativeBrowserTabs(): Promise<void> {
  if (!isTauriRuntime()) return;
  await tauriInvoke('browser_hide_all').catch(() => {});
}

export async function closeNativeBrowserTab(tabId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await tauriInvoke('browser_tab_close', { tabId }).catch(() => {});
}

/**
 * Keeps a native Tauri v2 child WebView2 aligned with a React host container,
 * handling ResizeObserver, window resize, maximize/restore, and DPI changes.
 */
export function useNativeBrowserBounds(
  hostRef: React.RefObject<HTMLDivElement | null>,
  tabId: string | null,
  enabled: boolean
) {
  const rafRef = useRef<number | null>(null);

  useEffect(() => {
    if (!enabled || !tabId || !isTauriRuntime()) return;
    const host = hostRef.current;
    if (!host) return;

    const sync = () => {
      if (rafRef.current !== null) cancelAnimationFrame(rafRef.current);
      rafRef.current = requestAnimationFrame(() => {
        const bounds = computeLogicalBounds(hostRef.current);
        void tauriInvoke('browser_tab_set_bounds', { tabId, bounds }).catch(() => {});
      });
    };

    const observer = new ResizeObserver(sync);
    observer.observe(host);
    window.addEventListener('resize', sync);
    const dprMedia = window.matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
    dprMedia.addEventListener?.('change', sync);

    sync();

    return () => {
      if (rafRef.current !== null) cancelAnimationFrame(rafRef.current);
      observer.disconnect();
      window.removeEventListener('resize', sync);
      dprMedia.removeEventListener?.('change', sync);
    };
  }, [hostRef, tabId, enabled]);
}
