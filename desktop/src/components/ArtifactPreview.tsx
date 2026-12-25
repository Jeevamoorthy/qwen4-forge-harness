import { useMemo, useState } from 'react';
import { api } from '../lib/api';
import { Download, ExternalLink, RefreshCw, Shield, ShieldOff } from 'lucide-react';

const OFFLINE_CSP = `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; connect-src 'none';">`;

export function ArtifactPreview({ html, title }: { html: string; title: string }) {
  const [offline, setOffline] = useState(false);
  const [reloadKey, setReloadKey] = useState(0);
  const [linkError, setLinkError] = useState('');
  const embeddedUrl = useMemo(() => {
    const doc = new DOMParser().parseFromString(html, 'text/html');
    const src = doc.querySelector('iframe[src]')?.getAttribute('src') || '';
    try { const u = new URL(src); return ['http:', 'https:'].includes(u.protocol) && !u.username && !u.password ? u.href : ''; }
    catch { return ''; }
  }, [html]);

  const srcDoc = useMemo(() => {
    if (!offline) return html;
    if (html.toLowerCase().includes('<head>')) {
      return html.replace(/<head>/i, `<head>${OFFLINE_CSP}`);
    }
    return `${OFFLINE_CSP}${html}`;
  }, [html, offline]);

  const openExternal = async () => {
    if (embeddedUrl) {
      try { await api.openUrl(embeddedUrl); setLinkError(''); }
      catch (e) { setLinkError(String(e)); }
      return;
    }
    const blob = new Blob([html], { type: 'text/html;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    window.open(url, '_blank', 'noopener,noreferrer');
    setTimeout(() => URL.revokeObjectURL(url), 5000);
  };

  const download = () => {
    const blob = new Blob([html], { type: 'text/html;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = title.endsWith('.html') ? title : `${title.replace(/\s+/g, '-').toLowerCase()}.html`;
    a.click();
    URL.revokeObjectURL(url);
  };

  return (
    <div className="flex flex-col h-full">
      <div
        className="flex items-center justify-between gap-2 px-3 py-1.5 border-b text-xs"
        style={{ borderColor: 'var(--border)', background: 'var(--bg-elevated)' }}
      >
        <div className="flex items-center gap-1.5 text-[var(--text-muted)] truncate">
          <span className="inline-block w-2 h-2 rounded-full" style={{ background: offline ? 'var(--success)' : 'var(--accent)' }} />
          <span className="truncate">{title}</span>
          <span className="px-1.5 py-0.5 rounded text-[10px] border" style={{ borderColor: 'var(--border)' }}>
            {offline ? 'Offline sandbox' : 'Sandboxed'}
          </span>
        </div>
        <div className="flex items-center gap-1 shrink-0">
          <button
            onClick={() => setOffline((v) => !v)}
            className="pressable flex items-center gap-1 px-2 py-1 rounded hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
            title={offline ? 'Allow HTTPS CDN imports' : 'Block external CDN requests'}
          >
            {offline ? <Shield className="w-3.5 h-3.5" style={{ color: 'var(--success)' }} /> : <ShieldOff className="w-3.5 h-3.5" />}
            <span>{offline ? 'Offline' : 'CDN'}</span>
          </button>
          <button
            onClick={() => setReloadKey((k) => k + 1)}
            className="pressable p-1 rounded hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
            title="Reload preview"
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={download}
            className="pressable p-1 rounded hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
            title="Download HTML"
          >
            <Download className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={openExternal}
            className="pressable flex items-center gap-1 px-2 py-1 rounded hover:bg-[var(--bg-hover)] text-[var(--text-muted)]"
            title={embeddedUrl ? 'Open actual website in browser' : 'Open HTML preview in browser'}
          >
            <ExternalLink className="w-3.5 h-3.5" />
            <span>{embeddedUrl ? 'Open site' : 'Open HTML'}</span>
          </button>
        </div>
      </div>
      {linkError && <div role="alert" className="px-2 text-xs text-red-400">{linkError}</div>}
      {/* Strict iframe sandbox: scripts allowed for WebGL2/Canvas, no same-origin/Tauri IPC access */}
      <iframe
        key={`${reloadKey}-${offline}`}
        title={title}
        sandbox="allow-scripts"
        srcDoc={srcDoc}
        className="flex-1 w-full border-0 bg-[#0b0d12]"
      />
    </div>
  );
}
