import { useEffect, useRef, useState } from 'react';
import { EditorState } from '@codemirror/state';
import { EditorView, lineNumbers } from '@codemirror/view';
import { oneDark } from '@codemirror/theme-one-dark';
import { javascript } from '@codemirror/lang-javascript';
import { html } from '@codemirror/lang-html';
import { css } from '@codemirror/lang-css';
import { rust } from '@codemirror/lang-rust';
import { python } from '@codemirror/lang-python';
import { json } from '@codemirror/lang-json';

function langExt(path?: string) {
  const ext = (path ?? '').split('.').pop()?.toLowerCase() ?? '';
  if (['ts', 'tsx', 'js', 'jsx', 'mjs'].includes(ext)) return javascript({ typescript: ext.startsWith('ts'), jsx: ext.endsWith('x') });
  if (ext === 'html' || ext === 'htm') return html();
  if (ext === 'css') return css();
  if (ext === 'rs') return rust();
  if (ext === 'py') return python();
  if (ext === 'json') return json();
  return [];
}

export function CodeViewer({ content, path, dark, isDiff, draft, onDraft, onSave }: {
  content: string; path?: string; dark: boolean; isDiff?: boolean; draft?: string;
  onDraft?: (text: string) => void; onSave?: (text: string) => Promise<void>;
}) {
  const host = useRef<HTMLDivElement>(null);
  const draftRef = useRef(draft ?? content);
  const changeRef = useRef(onDraft);
  changeRef.current = onDraft;
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  const save = async () => {
    if (!onSave || saving) return;
    setSaving(true); setError('');
    try { await onSave(draftRef.current); }
    catch (e) { setError(String(e)); }
    finally { setSaving(false); }
  };

  useEffect(() => {
    if (!host.current) return;
    if (isDiff) return;
    const state = EditorState.create({
      doc: draftRef.current,
      extensions: [
        lineNumbers(),
        EditorState.readOnly.of(!path || !onSave),
        EditorView.editable.of(!!path && !!onSave),
        EditorView.updateListener.of(update => {
          if (update.docChanged) {
            draftRef.current = update.state.doc.toString();
            changeRef.current?.(draftRef.current);
          }
        }),
        EditorView.lineWrapping,
        langExt(path),
        ...(dark ? [oneDark] : []),
        EditorView.theme({
          '&': { height: '100%', fontSize: '12.5px', backgroundColor: 'var(--bg)' },
          '.cm-scroller': { overflow: 'auto', fontFamily: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace' },
          '.cm-gutters': { backgroundColor: 'var(--bg-elevated)', borderRight: '1px solid var(--border)' },
        }),
      ],
    });
    const view = new EditorView({ state, parent: host.current });
    return () => view.destroy();
  }, [content, path, dark, isDiff, !!onSave]);

  if (isDiff) {
    const lines = content.split('\n');
    return (
      <div className="h-full overflow-auto font-mono text-[12px] leading-5 p-2 select-text">
        {lines.map((line, i) => {
          const bg =
            line.startsWith('+') && !line.startsWith('+++')
              ? 'var(--diff-add-bg)'
              : line.startsWith('-') && !line.startsWith('---')
                ? 'var(--diff-del-bg)'
                : 'transparent';
          const color =
            line.startsWith('+') && !line.startsWith('+++')
              ? 'var(--success)'
              : line.startsWith('-') && !line.startsWith('---')
                ? 'var(--danger)'
                : line.startsWith('@@')
                  ? 'var(--accent)'
                  : 'var(--text)';
          return (
            <div key={i} className="px-2 whitespace-pre rounded-[3px]" style={{ background: bg, color }}>
              {line || ' '}
            </div>
          );
        })}
      </div>
    );
  }

  return <div className="h-full flex flex-col" onKeyDown={e => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's' && onSave) { e.preventDefault(); void save(); }
  }}>
    {path && onSave && <div className="flex items-center gap-2 px-3 py-2 border-b text-xs" style={{ borderColor: 'var(--border)' }}>
      <span className="flex-1 truncate text-[var(--text-muted)]">{path}{draft !== undefined && draft !== content ? ' *' : ''}</span>
      <button disabled={saving || draft === undefined || draft === content} onClick={() => void save()}
        className="px-2 py-1 rounded border disabled:opacity-40">{saving ? 'Saving...' : 'Save'}</button>
    </div>}
    {error && <div role="alert" className="px-3 py-1 text-xs text-red-400">{error}</div>}
    <div ref={host} className="flex-1 min-h-0 w-full overflow-hidden" />
  </div>;
}
