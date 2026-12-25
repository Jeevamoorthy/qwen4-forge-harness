import { Briefcase, Code2, FileDiff, FileText, Globe, Sparkles, X } from 'lucide-react';
import { lazy, Suspense, useEffect } from 'react';
import type { RightTab } from '../lib/types';
import { BrowserPane } from './BrowserPane';
import { ArtifactPreview } from './ArtifactPreview';
import { ResumeStudioPane } from './ResumeStudioPane';
import { JobsTrackerPane } from './JobsTrackerPane';
import { closeNativeBrowserTab, hideAllNativeBrowserTabs } from '../hooks/useNativeBrowser';
const ModelPreview = lazy(() => import('./ModelPreview').then(m => ({ default: m.ModelPreview })));
const CodeViewer = lazy(() => import('./CodeViewer').then(m => ({ default: m.CodeViewer })));

export function RightPane({
  tabs,
  activeId,
  dark,
  onSelect,
  onClose,
  onDraft,
  onSave,
}: {
  tabs: RightTab[];
  activeId: string | null;
  dark: boolean;
  onSelect: (id: string) => void;
  onClose: (id: string) => void;
  onDraft: (id: string, text: string) => void;
  onSave: (id: string, text: string) => Promise<void>;
}) {
  const active = tabs.length ? (tabs.find((t) => t.id === activeId) ?? tabs[tabs.length - 1]) : null;

  // Hide all native WebView2 overlays whenever a non-web tab (or no tab) is active.
  useEffect(() => {
    if (!active || active.kind !== 'web') {
      void hideAllNativeBrowserTabs();
    }
  }, [active]);

  if (!tabs.length || !active) return null;

  return (
    <div className="flex flex-col h-full border-l min-w-0" style={{ borderColor: 'var(--border)', background: 'var(--bg)' }}>
      <div
        className="flex items-center gap-1 px-2 h-10 border-b overflow-x-auto shrink-0 glass"
        style={{ borderColor: 'var(--border)' }}
      >
        {tabs.map((tab) => {
          const isAct = tab.id === active.id;
          const Icon = tab.kind === 'web' ? Globe : tab.kind === 'resume' ? FileText : tab.kind === 'jobs' ? Briefcase : tab.kind === 'artifact' ? Sparkles : tab.kind === 'diff' ? FileDiff : Code2;
          return (
            <div
              key={tab.id}
              onClick={() => onSelect(tab.id)}
              className={`pressable flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-xs cursor-pointer shrink-0 max-w-[180px] ${
                isAct
                  ? 'bg-[var(--bg-card)] text-[var(--text)] border border-[var(--border-strong)]'
                  : 'text-[var(--text-muted)] hover:bg-[var(--bg-hover)]'
              }`}
            >
              <Icon className="w-3.5 h-3.5 shrink-0" style={isAct && tab.kind === 'artifact' ? { color: 'var(--accent)' } : undefined} />
              <span className="truncate">{tab.title}</span>
              <button
                onClick={(e) => {
                  e.stopPropagation();
                  if (tab.kind === 'web' && tab.id.startsWith('tab_')) {
                    void closeNativeBrowserTab(tab.id);
                  }
                  onClose(tab.id);
                }}
                className="p-0.5 rounded hover:bg-[var(--bg-hover)] text-[var(--text-dim)]"
                title="Close tab"
              >
                <X className="w-3 h-3" />
              </button>
            </div>
          );
        })}
      </div>

      <div className="flex-1 min-h-0 overflow-hidden">
        <Suspense fallback={<div className="p-4 text-sm text-[var(--text-muted)]">Loading preview...</div>}>
        {active.kind === 'web' ? <BrowserPane key={active.id} tabId={active.id.startsWith('tab_') ? active.id : undefined} initialUrl={active.content} /> : active.kind === 'resume' ? <ResumeStudioPane key={active.id} /> : active.kind === 'jobs' ? <JobsTrackerPane key={active.id} /> : active.kind === 'artifact' ? (
          active.artifactKind === 'glb' ? <ModelPreview base64={active.content} title={active.title} /> : <ArtifactPreview html={active.content} title={active.title} />
        ) : (
          <CodeViewer key={active.id} content={active.content} path={active.path} dark={dark} isDiff={active.kind === 'diff'}
            draft={active.draft} onDraft={text => onDraft(active.id, text)}
            onSave={active.kind === 'code' && active.path ? text => onSave(active.id, text) : undefined} />
        )}
        </Suspense>
      </div>
    </div>
  );
}
