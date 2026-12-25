import { useEffect, useState } from 'react';
import { ChevronRight, Loader2 } from 'lucide-react';
import type { StepItem } from '../lib/types';

export function ThinkingTimeline({ steps, running = false, lastActivity, engineProcessing }: {
  steps: StepItem[]; running?: boolean; lastActivity?: { current: number }; engineProcessing?: boolean | null;
}) {
  const [groupOpen, setGroupOpen] = useState(false);
  const [showAll, setShowAll] = useState(false);
  const [openIdx, setOpenIdx] = useState<Record<number, boolean>>({});

  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [running]);

  // Hide empty <think></think> noise completely.
  const visible = steps.filter((s) => s.kind === 'tool' || s.raw.trim().length > 0 || !s.done);
  if (!visible.length && !running) return null;
  // Consecutive reasoning headings often repeat across token chunks.
  // Group their display while retaining the underlying text.
  const groups: Array<{ step: StepItem; count: number }> = [];
  for (const step of visible) {
    const last = groups[groups.length - 1];
    if (last && step.kind === 'thinking' && last.step.kind === 'thinking'
      && step.title === last.step.title && step.done && last.step.done) {
      last.count++;
      last.step = { ...last.step, raw: [last.step.raw, step.raw].filter(Boolean).join("\n") };
    } else groups.push({ step: { ...step }, count: 1 });
  }
  const shown = showAll || groups.length <= 8 ? groups : groups.slice(-8);


  const active = running;
  const current = [...visible].reverse().find(s => !s.done);
  const seconds = Math.max(0, Math.floor((now - (lastActivity?.current ?? now)) / 1000));
  const label = active
    ? (seconds >= 30 ? `${engineProcessing ? 'Engine generating' : 'Waiting for update'} · ${seconds}s` : current?.title ?? 'Working · waiting for model')
    : `Activity · ${visible.length} step${visible.length === 1 ? '' : 's'}`;
  return (
    <div className="mb-2.5">
      <button
        onClick={() => setGroupOpen((v) => !v)}
        className="pressable inline-flex items-center gap-1.5 text-[12px] text-[var(--text-dim)] hover:text-[var(--text-muted)]"
      >
        {active && <Loader2 className="w-3 h-3 animate-spin" style={{ color: 'var(--accent)' }} />}
        <span>{label}</span>
        {active && seconds < 30 && <span className="tabular opacity-70">· {seconds}s since update</span>}
        <ChevronRight className={`w-3 h-3 transition-transform duration-150 ${groupOpen || active ? 'rotate-90' : ''}`} />
      </button>

      {groupOpen && visible.length > 0 && (
        <div className="mt-1.5 space-y-0.5 pl-1 border-l" style={{ borderColor: 'var(--border)' }}>
          {!showAll && groups.length > 8 && <button className="px-2 py-1 text-xs text-[var(--text-muted)]"
            onClick={() => setShowAll(true)}>Show {groups.length - 8} earlier steps</button>}
          {shown.map(({ step, count }) => {
            const isOpen = !!openIdx[step.index];
            const hasDetails = step.raw.trim().length > 0;
            return (
              <div key={`${step.turn_id}-${step.index}`}>
                <button
                  onClick={() => hasDetails && setOpenIdx((p) => ({ ...p, [step.index]: !p[step.index] }))}
                  className={`pressable w-full flex items-center gap-1.5 px-2 py-1 rounded-md text-left text-[12px] ${
                    hasDetails ? 'hover:bg-[var(--bg-hover)] cursor-pointer' : 'cursor-default'
                  }`}
                >
                  {!step.done && running ? (
                    <Loader2 className="w-3 h-3 animate-spin shrink-0" style={{ color: 'var(--accent)' }} />
                  ) : (
                    <span className="w-1 h-1 rounded-full shrink-0" style={{ background: 'var(--text-dim)' }} />
                  )}
                  <span className="truncate flex-1 font-mono text-[11.5px] text-[var(--text-muted)]">{step.title}{count > 1 ? ` ×${count}` : ''}</span>
                  {hasDetails && (
                    <ChevronRight
                      className={`w-3 h-3 text-[var(--text-dim)] shrink-0 transition-transform duration-150 ${isOpen ? 'rotate-90' : ''}`}
                    />
                  )}
                </button>
                {isOpen && hasDetails && (
                  <pre
                    className="ml-4 mr-1 my-1 px-2.5 py-2 rounded-lg text-[11px] leading-relaxed font-mono whitespace-pre-wrap break-words max-h-56 overflow-auto border select-text"
                    style={{
                      color: 'var(--text-muted)',
                      background: 'var(--bg-elevated)',
                      borderColor: 'var(--border)',
                    }}
                  >
                    {step.raw}
                  </pre>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
