import { useEffect, useMemo, useRef, useState } from 'react';
import { FileCode2, MessageSquare, Search, Settings, Plus } from 'lucide-react';
import { api } from '../lib/api';
import type { FileEntry, SessionSummary } from '../lib/types';

export function CommandPalette({ sessions, files, onClose, onSession, onFile, onNew, onSettings }: {
  sessions: SessionSummary[]; files: FileEntry[]; onClose: () => void;
  onSession: (id: string) => void; onFile: (path: string) => void;
  onNew: () => void; onSettings: () => void;
}) {
  const [query, setQuery] = useState('');
  const [hits, setHits] = useState<Array<{ session_id: string; snippet: string }>>([]);
  const [selected, setSelected] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => { input.current?.focus(); }, []);
  useEffect(() => {
    let valid = true;
    setHits([]);
    if (query.trim().length < 2) return;
    const timer = setTimeout(() => {
      api.search(query.trim()).then(r => { if (valid) setHits(r.results); }).catch(() => {});
    }, 250);
    return () => { valid = false; clearTimeout(timer); };
  }, [query]);
  const items = useMemo(() => {
    const q = query.toLowerCase().trim();
    const actions = [
      { key: 'new', label: 'New session', detail: 'Action', icon: Plus, run: onNew },
      { key: 'settings', label: 'Open settings', detail: 'Action', icon: Settings, run: onSettings },
      ...sessions.map(s => ({ key: 's-' + s.id, label: s.title, detail: 'Session', icon: MessageSquare, run: () => onSession(s.id) })),
      ...files.filter(f => !f.is_dir).map(f => ({ key: 'f-' + f.path, label: f.path, detail: 'File', icon: FileCode2, run: () => onFile(f.path) })),
    ];
    const matches = actions.filter(a => !q || (a.label + ' ' + a.detail).toLowerCase().includes(q));
    const seen = new Set(matches.map(a => a.key));
    for (const h of hits) {
      const key = 's-' + h.session_id;
      if (seen.has(key)) continue;
      seen.add(key);
      matches.push({ key, label: h.snippet, detail: 'Message', icon: MessageSquare, run: () => onSession(h.session_id) });
    }
    return matches.slice(0, 30);
  }, [query, hits, sessions, files, onNew, onSettings, onSession, onFile]);
  const choose = (index: number) => { const item = items[index]; if (item) { onClose(); item.run(); } };
  return <div className="fixed inset-0 z-50 flex justify-center items-start pt-[12vh] bg-black/45" onMouseDown={onClose}>
    <div role="dialog" aria-modal="true" aria-label="Search Forge" onMouseDown={e => e.stopPropagation()}
      className="w-[min(620px,90vw)] rounded-xl border shadow-2xl overflow-hidden" style={{ background: 'var(--bg-elevated)', borderColor: 'var(--border)' }}>
      <div className="flex items-center gap-3 px-4 py-3 border-b" style={{ borderColor: 'var(--border)' }}>
        <Search size={17}/><input ref={input} value={query} placeholder="Search chats, files and actions"
          className="flex-1 bg-transparent outline-none text-sm" onChange={e => { setQuery(e.target.value); setSelected(0); }}
          onKeyDown={e => {
            if (e.key === 'Escape') onClose();
            if (e.key === 'ArrowDown') { e.preventDefault(); setSelected(i => Math.min(i + 1, items.length - 1)); }
            if (e.key === 'ArrowUp') { e.preventDefault(); setSelected(i => Math.max(0, i - 1)); }
            if (e.key === 'Enter') { e.preventDefault(); choose(selected); }
          }}/>
        <button onClick={onClose} className="text-xs text-[var(--text-muted)]">Esc</button>
      </div>
      <div className="max-h-[55vh] overflow-auto p-2">
        {!items.length && <div className="px-3 py-4 text-sm text-[var(--text-muted)]">No results</div>}
        {items.map((item, i) => <button key={item.key} onClick={() => choose(i)} onMouseEnter={() => setSelected(i)}
          className="w-full flex items-center gap-3 px-3 py-2 rounded-md text-left text-sm"
          style={{ background: i === selected ? 'var(--bg-active)' : 'transparent' }}>
          <item.icon size={15}/><span className="flex-1 truncate">{item.label}</span>
          <span className="text-xs text-[var(--text-muted)]">{item.detail}</span>
        </button>)}
      </div>
    </div>
  </div>;
}
