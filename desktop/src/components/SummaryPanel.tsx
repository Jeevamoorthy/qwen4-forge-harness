import { useEffect, useMemo, useState } from 'react';
import { ExternalLink, GitBranch, Link, Plus, RefreshCw, X } from 'lucide-react';
import { api } from '../lib/api';
import type { ChatMessage } from '../lib/types';
import { openWebPreview } from './WebLinks';

export function SummaryPanel({ sessionId, messages, running, onFile, onClose }: {
  sessionId: string; messages: ChatMessage[]; running: boolean;
  onFile: (path: string) => void; onClose: () => void;
}) {
  const [changes, setChanges] = useState<Awaited<ReturnType<typeof api.changes>> | null>(null);
  const [error, setError] = useState('');
  const [manual, setManual] = useState<string[]>([]);
  const [adding, setAdding] = useState(false);
  const [input, setInput] = useState('');
  const [all, setAll] = useState(false);
  const [refresh, setRefresh] = useState(0);
  useEffect(() => {
    let valid = true;
    const load = () => api.changes().then(v => { if (valid) { setChanges(v); setError(''); } })
      .catch(() => { if (valid) setError('Workspace changes temporarily unavailable'); });
    void load();
    const timer = running ? setInterval(load, 10000) : undefined;
    return () => { valid = false; clearInterval(timer); };
  }, [running, refresh]);
  useEffect(() => {
    try { setManual(JSON.parse(localStorage.getItem('q4_sources_' + sessionId) || '[]')); }
    catch { setManual([]); }
    setAll(false);
  }, [sessionId]);
  const sources = useMemo(() => {
    const found = new Set(manual);
    for (const m of messages) {
      for (const url of m.content.match(/https?:\/\/[^\s<>"'`)\]]+/g) ?? []) found.add(url.replace(/[.,;]+$/, ''));
      for (const step of m.steps ?? []) {
        for (const url of step.raw.match(/https?:\/\/[^\s<>"'`)\]]+/g) ?? []) found.add(url.replace(/[.,;]+$/, ''));
      }
    }
    return [...found];
  }, [messages, manual]);
  const save = (next: string[]) => {
    setManual(next);
    localStorage.setItem('q4_sources_' + sessionId, JSON.stringify(next));
  };
  const add = () => {
    try {
      const raw = input.trim();
      if (raw.startsWith('file:')) {
        const path = raw.slice(5).trim();
        if (!path || path.includes('..') || /^[A-Za-z]:|^[\\/]/.test(path)) throw new Error();
        save([...new Set([...manual, 'file:' + path])]);
        setInput(''); setAdding(false); setError(''); return;
      }
      const url = new URL(raw);
      if (!['http:', 'https:'].includes(url.protocol)) throw new Error();
      save([...new Set([...manual, url.href])]); setInput(''); setAdding(false); setError('');
    } catch { setError('Enter an HTTP URL or file:relative/path'); }
  };
  return <aside className="h-full w-72 shrink-0 border-l overflow-y-auto p-4 text-sm" style={{ borderColor: 'var(--border)', background: 'var(--bg)' }}>
    <div className="flex items-center justify-between mb-6 font-semibold">Summary
      <button onClick={onClose} title="Close summary"><X size={16}/></button>
    </div>
    <div className="flex items-center justify-between text-[var(--text-muted)] mb-3">Changes
      <button onClick={() => setRefresh(n => n + 1)} title="Refresh changes"><RefreshCw size={14}/></button>
    </div>
    {changes?.repo ? <>
      <div className="flex items-center gap-2 mb-3"><GitBranch size={15}/><span className="truncate">{changes.branch}</span>
        <span className="ml-auto text-xs text-[var(--text-muted)]">{changes.count ?? changes.files.length} files</span></div>
      {changes.files.slice(0, 12).map(f => <button key={f.path} onClick={() => onFile(f.path)} className="flex w-full gap-2 text-left py-1 hover:bg-[var(--bg-hover)]">
        <span className="text-xs text-[var(--text-muted)]">{f.status.trim()}</span><span className="truncate">{f.path}</span></button>)}
      {(changes.count ?? changes.files.length) > 12 && <div className="text-xs text-[var(--text-muted)]">Showing first 12 changes</div>}
    </> : <div className="text-xs text-[var(--text-muted)]">No Git repository detected</div>}
    <div className="mt-7 mb-3 flex items-center justify-between text-[var(--text-muted)]">Sources
      <button onClick={() => setAdding(!adding)} title="Add source"><Plus size={17}/></button></div>
    {adding && <form onSubmit={e => { e.preventDefault(); add(); }} className="flex gap-1 mb-3">
      <input value={input} onChange={e => setInput(e.target.value)} placeholder="https://…" className="min-w-0 flex-1 border rounded px-2"/>
      <button type="submit">Add</button></form>}
    {(all ? sources : sources.slice(0, 5)).map(url => <div key={url} className="flex items-center gap-2 py-1.5">
      <Link size={14} className="shrink-0"/>{url.startsWith('file:') ? <button className="truncate text-left hover:underline" onClick={() => onFile(url.slice(5))}>{url.slice(5)}</button> : <>
        <button className="truncate text-left hover:underline text-[var(--accent)] flex-1 min-w-0" title="Open in right-side browser" onClick={() => openWebPreview(url)}>{url}</button>
        <a href={url} target="_blank" rel="noreferrer" title="Open in external browser" className="shrink-0 text-[var(--text-muted)] hover:text-[var(--text)]"><ExternalLink size={12}/></a>
      </>}
      {manual.includes(url) && <button className="ml-auto shrink-0" title="Remove source" onClick={() => save(manual.filter(x => x !== url))}><X size={12}/></button>}
    </div>)}
    {!sources.length && <div className="text-xs text-[var(--text-muted)]">No links referenced yet</div>}
    {sources.length > 5 && <button onClick={() => setAll(!all)} className="text-xs mt-2">{all ? 'Show less' : 'View all'}</button>}
    {error && <div className="text-xs text-red-400 mt-3">{error}</div>}
  </aside>;
}
