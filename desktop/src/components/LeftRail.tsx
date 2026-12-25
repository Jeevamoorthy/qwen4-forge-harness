import { useState } from 'react';
import { ChevronDown, ChevronRight, FileCode2, Folder, FolderOpen, Plus, RefreshCw, Search, Trash2 } from 'lucide-react';
import type { FileEntry, SessionSummary } from '../lib/types';

function gitColor(code: string) {
  if (!code) return 'transparent';
  if (code.includes('A') || code.includes('?')) return 'var(--success)';
  if (code.includes('D')) return 'var(--danger)';
  return 'var(--warn)';
}

export function LeftRail({
  sessions,
  activeSessionId,
  files,
  workspace,
  onSelectSession,
  onNewSession,
  onDeleteSession,
  onOpenFile,
  onRefreshFiles,
  onChangeFolder,
}: {
  sessions: SessionSummary[];
  activeSessionId: string;
  files: FileEntry[];
  workspace: string;
  onSelectSession: (id: string) => void;
  onNewSession: () => void;
  onDeleteSession: (id: string) => void;
  onOpenFile: (path: string) => void;
  onRefreshFiles: () => void;
  onChangeFolder: (path: string) => void;
}) {
  const [tab, setTab] = useState<'files' | 'sessions'>('sessions');
  const [folderInput, setFolderInput] = useState(workspace);
  const [editingFolder, setEditingFolder] = useState(false);
  const [collapsed, setCollapsed] = useState<Set<string>>(() => new Set());
  const [fileQuery, setFileQuery] = useState('');
  const visibleFiles = files.filter(f => {
    if (fileQuery.trim()) return f.path.toLowerCase().includes(fileQuery.trim().toLowerCase());
    const path = f.path.replace(/\\/g, '/');
    return ![...collapsed].some(dir => path.startsWith(dir.replace(/\\/g, '/').replace(/\/$/, '') + '/'));
  });

  const shortWs = workspace.split(/[\\/]/).filter(Boolean).pop() || 'workspace';

  return (
    <aside
      className="w-[244px] shrink-0 flex flex-col border-r h-full select-none"
      style={{ borderColor: 'var(--border)', background: 'var(--bg-elevated)' }}
    >
      {/* Clean top brand + New Chat row (Codex / Claude Code style) */}
      <div className="px-3 pt-3 pb-2 space-y-2">
        <button
          onClick={onNewSession}
          className="pressable w-full flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[12.5px] font-medium text-[var(--text)] hover:bg-[var(--bg-hover)]"
        >
          <Plus className="w-3.5 h-3.5 text-[var(--text-muted)]" />
          <span>New session</span>
        </button>

        <div className="flex items-center gap-0.5 text-[11.5px] px-1">
          <button
            onClick={() => setTab('sessions')}
            className={`pressable px-2 py-1 rounded-md font-medium ${
              tab === 'sessions' ? 'bg-[var(--bg-active)] text-[var(--text)]' : 'text-[var(--text-dim)] hover:text-[var(--text-muted)]'
            }`}
          >
            Recents
          </button>
          <button
            onClick={() => setTab('files')}
            className={`pressable px-2 py-1 rounded-md font-medium ${
              tab === 'files' ? 'bg-[var(--bg-active)] text-[var(--text)]' : 'text-[var(--text-dim)] hover:text-[var(--text-muted)]'
            }`}
          >
            Files
          </button>
          <div className="flex-1" />
          {tab === 'files' && (
            <button
              onClick={onRefreshFiles}
              className="pressable p-1 rounded hover:bg-[var(--bg-hover)] text-[var(--text-dim)]"
              title="Refresh files"
            >
              <RefreshCw className="w-3 h-3" />
            </button>
          )}
        </div>
      </div>

      {/* Scrollable list */}
      <div className="flex-1 overflow-auto px-2 pb-2 space-y-0.5">
        {tab === 'sessions' ? (
          <>
            {sessions.map((s) => {
              const active = s.id === activeSessionId;
              return (
                <div
                  key={s.id}
                  onClick={() => onSelectSession(s.id)}
                  className={`pressable group flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[12.5px] cursor-pointer ${
                    active ? 'bg-[var(--bg-active)] text-[var(--text)] font-medium' : 'text-[var(--text-muted)] hover:bg-[var(--bg-hover)]'
                  }`}
                >
                  <span className="truncate flex-1">{s.title || 'Untitled chat'}</span>
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      onDeleteSession(s.id);
                    }}
                    className="opacity-0 group-hover:opacity-100 p-0.5 rounded hover:bg-[var(--bg)] text-[var(--text-dim)] hover:text-[var(--danger)]"
                    title="Delete session"
                  >
                    <Trash2 className="w-3 h-3" />
                  </button>
                </div>
              );
            })}
            {!sessions.length && (
              <div className="px-2 py-6 text-center text-[11.5px] text-[var(--text-dim)]">No conversations yet.</div>
            )}
          </>
        ) : (
          <>
            <label className="flex items-center gap-2 px-2 py-1.5 text-[var(--text-dim)]">
              <Search size={13} />
              <input value={fileQuery} onChange={e => setFileQuery(e.target.value)} placeholder="Filter files…"
                className="min-w-0 w-full bg-transparent outline-none text-[12px]" aria-label="Filter files" />
            </label>
            {visibleFiles.map((f) => (
              <button
                key={f.path}
                onClick={() => {
                  if (!f.is_dir) { onOpenFile(f.path); return; }
                  setCollapsed(prev => {
                    const next = new Set(prev);
                    if (next.has(f.path)) next.delete(f.path); else next.add(f.path);
                    return next;
                  });
                }}
                aria-expanded={f.is_dir ? !collapsed.has(f.path) : undefined}
                style={{ paddingLeft: `${8 + f.depth * 12}px` }}
                className={`pressable w-full flex items-center gap-1.5 pr-2 py-1 rounded-md text-[12px] text-left ${
                  f.is_dir ? 'text-[var(--text-muted)] hover:bg-[var(--bg-hover)] cursor-pointer' : 'text-[var(--text)] hover:bg-[var(--bg-hover)] cursor-pointer'
                }`}
              >
                {f.is_dir ? (
                  <>{collapsed.has(f.path) ? <ChevronRight size={11}/> : <ChevronDown size={11}/>}<Folder className="w-3.5 h-3.5 shrink-0 text-[var(--text-dim)]" /></>
                ) : (
                  <FileCode2 className="w-3.5 h-3.5 shrink-0 text-[var(--text-dim)]" />
                )}
                <span className="truncate flex-1">{f.name}</span>
                {f.git && (
                  <span className="text-[10px] font-mono font-semibold shrink-0" style={{ color: gitColor(f.git) }}>
                    {f.git}
                  </span>
                )}
              </button>
            ))}
            {!files.length && <div className="px-2 py-6 text-center text-[11.5px] text-[var(--text-dim)]">Empty folder.</div>}
          </>
        )}
      </div>

      {/* Subtle footer workspace picker */}
      <div className="px-3 py-2 border-t" style={{ borderColor: 'var(--border)' }}>
        {editingFolder ? (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              onChangeFolder(folderInput);
              setEditingFolder(false);
            }}
          >
            <input
              autoFocus
              value={folderInput}
              onChange={(e) => setFolderInput(e.target.value)}
              onBlur={() => setEditingFolder(false)}
              className="w-full px-2 py-1 rounded text-[11px] border outline-none"
              style={{ background: 'var(--bg)', borderColor: 'var(--accent)', color: 'var(--text)' }}
            />
          </form>
        ) : (
          <button
            onClick={() => {
              setFolderInput(workspace);
              setEditingFolder(true);
            }}
            className="pressable w-full flex items-center gap-2 text-left text-[12px] text-[var(--text-muted)] hover:text-[var(--text)]"
            title={workspace}
          >
            <FolderOpen className="w-3.5 h-3.5 shrink-0 text-[var(--text-dim)]" />
            <span className="truncate">{shortWs}</span>
          </button>
        )}
      </div>
    </aside>
  );
}
