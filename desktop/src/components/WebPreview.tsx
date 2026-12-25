import { useState } from 'react';
import { ArrowLeft, ArrowRight, ExternalLink, RefreshCw } from 'lucide-react';
import { api } from '../lib/api';

function safeUrl(raw: string): string | null {
  try {
    const u = new URL(raw);
    if (!['http:', 'https:'].includes(u.protocol) || u.username || u.password || u.origin === window.location.origin) return null;
    return u.href;
  } catch { return null; }
}

export function WebPreview({ initialUrl }: { initialUrl: string }) {
  const [history, setHistory] = useState([initialUrl]);
  const [index, setIndex] = useState(0);
  const [address, setAddress] = useState(initialUrl);
  const [revision, setRevision] = useState(0);
  const [error, setError] = useState('');
  const url = history[index];
  const go = () => {
    const next = safeUrl(address.trim());
    if (!next) { setError('Enter a valid HTTP or HTTPS address outside Forge.'); return; }
    setError('');
    setHistory(h => [...h.slice(0, index + 1), next]); setIndex(index + 1); setAddress(next);
  };
  const move = (n: number) => { setIndex(n); setAddress(history[n]); setError(''); };
  return <div className="flex flex-col h-full min-h-0">
    <div className="flex items-center gap-1 px-2 py-2 border-b text-xs" style={{ borderColor: 'var(--border)' }}>
      <button title="Back" disabled={index === 0} onClick={() => move(index - 1)} className="p-1 disabled:opacity-30"><ArrowLeft size={15}/></button>
      <button title="Forward" disabled={index >= history.length - 1} onClick={() => move(index + 1)} className="p-1 disabled:opacity-30"><ArrowRight size={15}/></button>
      <button title="Reload preview" onClick={() => setRevision(v => v + 1)} className="p-1"><RefreshCw size={15}/></button>
      <form onSubmit={e => { e.preventDefault(); go(); }} className="flex-1 min-w-0">
        <input aria-label="Web address" value={address} onChange={e => setAddress(e.target.value)}
          className="w-full rounded-md border px-2 py-1 bg-[var(--bg-card)]" />
      </form>
      <button title="Open in browser" className="flex items-center gap-1 px-2 py-1 rounded border"
        onClick={async () => { try { await api.openUrl(url); setError(''); } catch (e) { setError(String(e)); } }}>
        <ExternalLink size={14}/> <span>Browser</span>
      </button>
    </div>
    <div className="px-3 py-1 text-[11px] text-[var(--text-muted)]">
      Some sites block embedding. Use Browser for sign-in or if the page is refused.
    </div>
    {error && <div role="alert" className="px-3 py-1 text-xs text-red-400">{error}</div>}
    <iframe key={url + revision} title="Website preview" src={safeUrl(url) ?? 'about:blank'}
      sandbox="allow-scripts allow-forms allow-same-origin allow-popups allow-popups-to-escape-sandbox allow-downloads"
      referrerPolicy="strict-origin-when-cross-origin" className="flex-1 min-h-0 w-full border-0 bg-white" />
  </div>;
}
