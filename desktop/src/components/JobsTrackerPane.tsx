import { useCallback, useEffect, useState } from 'react';
import { Download, Lightbulb, RefreshCw } from 'lucide-react';

type SubTab = 'apps' | 'projects' | 'ideas' | 'settings';

export function JobsTrackerPane() {
  const [tab, setTab] = useState<SubTab>('apps');
  const [apps, setApps] = useState<any[]>([]);
  const [projects, setProjects] = useState<any[]>([]);
  const [ideas, setIdeas] = useState<any[]>([]);
  const [gaps, setGaps] = useState<any[]>([]);
  const [settings, setSettings] = useState<Record<string, string>>({});
  const [statusMsg, setStatusMsg] = useState('');
  const [busy, setBusy] = useState(false);

  const refreshAll = useCallback(async () => {
    setBusy(true);
    try {
      const [a, p, i, s] = await Promise.all([
        fetch('/api/jobs/list').then((r) => r.json()).catch(() => []),
        fetch('/api/projects/list').then((r) => r.json()).catch(() => []),
        fetch('/api/ideas/list').then((r) => r.json()).catch(() => ({ ideas: [], gaps: [] })),
        fetch('/api/profile/settings').then((r) => r.json()).catch(() => ({})),
      ]);
      setApps(Array.isArray(a) ? a : []);
      setProjects(Array.isArray(p) ? p : []);
      setIdeas(Array.isArray(i?.ideas) ? i.ideas : []);
      setGaps(Array.isArray(i?.gaps) ? i.gaps : []);
      setSettings(s && typeof s === 'object' ? s : {});
    } finally {
      setBusy(false);
    }
  }, []);

  useEffect(() => {
    void refreshAll();
  }, [refreshAll]);

  const syncGithub = async () => {
    setBusy(true);
    setStatusMsg('Syncing GitHub repos & READMEs...');
    try {
      const res = await fetch('/api/projects/sync', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({}) });
      const data = await res.json();
      setStatusMsg(res.ok ? `Synced ${data.synced ?? 0} GitHub projects.` : data.error || 'GitHub sync failed.');
      await refreshAll();
    } finally {
      setBusy(false);
    }
  };

  const genIdeas = async () => {
    setBusy(true);
    setStatusMsg('Analyzing recurring JD skill gaps...');
    try {
      const res = await fetch('/api/ideas/generate', { method: 'POST' });
      const data = await res.json();
      setStatusMsg(res.ok ? `Generated ${Array.isArray(data) ? data.length : 0} project ideas.` : 'Idea generation failed.');
      await refreshAll();
    } finally {
      setBusy(false);
    }
  };

  const saveSetting = async (key: string, value: string) => {
    setSettings((s) => ({ ...s, [key]: value }));
    await fetch('/api/profile/settings', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ key, value }),
    });
  };

  return (
    <div className="h-full min-h-0 flex flex-col text-xs" style={{ background: 'var(--bg)' }}>
      <div className="flex items-center gap-1 px-2 py-2 border-b shrink-0" style={{ borderColor: 'var(--border)' }}>
        {(['apps', 'projects', 'ideas', 'settings'] as SubTab[]).map((t) => (
          <button
            key={t}
            onClick={() => setTab(t)}
            className={`px-2 py-1 rounded capitalize ${tab === t ? 'bg-[var(--bg-card)] border border-[var(--border-strong)] font-semibold' : 'text-[var(--text-muted)] hover:bg-[var(--bg-hover)]'}`}
          >
            {t === 'apps' ? `Jobs (${apps.length})` : t === 'projects' ? `Projects (${projects.length})` : t === 'ideas' ? `Ideas (${ideas.length})` : 'Settings'}
          </button>
        ))}
        <button onClick={() => void refreshAll()} disabled={busy} className="ml-auto p-1" title="Refresh">
          <RefreshCw size={13} />
        </button>
        <a href="/api/jobs/export.csv" download="applied_jobs.csv" className="p-1" title="Export CSV">
          <Download size={13} />
        </a>
      </div>

      {statusMsg && <div className="px-3 py-1.5 text-[11px] text-emerald-400 border-b" style={{ borderColor: 'var(--border)' }}>{statusMsg}</div>}

      <div className="flex-1 min-h-0 overflow-y-auto p-3 space-y-2">
        {tab === 'apps' && (
          apps.length ? apps.map((a) => (
            <div key={a.id} className="p-2.5 rounded border border-[var(--border)] bg-[var(--bg-card)] space-y-1">
              <div className="flex items-center justify-between gap-2">
                <div className="font-semibold truncate">{a.company} — {a.role}</div>
                <span className={`px-1.5 py-0.5 rounded text-[10px] ${a.status === 'applied' ? 'bg-emerald-500/15 text-emerald-400' : a.status === 'skipped' ? 'bg-amber-500/15 text-amber-400' : 'bg-[var(--bg-hover)]'}`}>
                  {a.status}
                </span>
              </div>
              <div className="text-[11px] text-[var(--text-muted)] flex flex-wrap gap-2">
                <span>{a.salary_raw || (a.salary_undisclosed ? 'Salary undisclosed' : 'N/A')}</span>
                {a.salary_inr_lpa != null && <span>≈ ₹{Number(a.salary_inr_lpa).toFixed(1)} LPA</span>}
                <span>{a.country || 'IN'}</span>
                {a.experience_req && <span>{a.experience_req}</span>}
              </div>
              {a.skip_reason && <div className="text-[10px] text-amber-400">Skip: {a.skip_reason}</div>}
            </div>
          )) : <div className="text-[var(--text-muted)]">No applications logged yet in SQLite (`qee.db`).</div>
        )}

        {tab === 'projects' && (
          <div className="space-y-2">
            <button onClick={() => void syncGithub()} disabled={busy} className="px-2.5 py-1 rounded bg-emerald-600 text-white hover:bg-emerald-500">
              Sync GitHub Repos
            </button>
            {projects.map((p) => (
              <div key={p.id} className="p-2.5 rounded border border-[var(--border)] bg-[var(--bg-card)] space-y-1">
                <div className="flex justify-between">
                  <span className="font-semibold">{p.name}</span>
                  <span className="text-[10px] text-[var(--text-muted)]">{p.source} · ★{p.stars || 0}</span>
                </div>
                {p.description && <div className="text-[11px] text-[var(--text-muted)]">{p.description}</div>}
                {p.readme_summary && <div className="text-[10px] opacity-80">{p.readme_summary}</div>}
              </div>
            ))}
          </div>
        )}

        {tab === 'ideas' && (
          <div className="space-y-2">
            <button onClick={() => void genIdeas()} disabled={busy} className="flex items-center gap-1 px-2.5 py-1 rounded bg-emerald-600 text-white hover:bg-emerald-500">
              <Lightbulb size={12} /> Generate Ideas From Skill Gaps
            </button>
            {gaps.length > 0 && (
              <div className="p-2 rounded border border-[var(--border)] bg-[var(--bg-card)] text-[10px]">
                Top gaps: {gaps.map((g) => `${g.skill} (${g.count})`).join(' · ')}
              </div>
            )}
            {ideas.map((idea) => (
              <div key={idea.id} className="p-2.5 rounded border border-[var(--border)] bg-[var(--bg-card)] space-y-1">
                <div className="font-semibold">{idea.title}</div>
                <div className="text-[11px] text-[var(--text-muted)]">{idea.problem}</div>
                {idea.resume_bullet_preview && <div className="text-[10px] text-emerald-400">Bullet: {idea.resume_bullet_preview}</div>}
              </div>
            ))}
          </div>
        )}

        {tab === 'settings' && (
          <div className="space-y-2">
            {[
              ['github_url', 'GitHub URL'],
              ['linkedin_url', 'LinkedIn URL'],
              ['default_resume_pdf', 'Default PDF Path'],
              ['india_salary_floor_lpa', 'India Min Salary (LPA)'],
              ['foreign_remote_floor_lpa', 'Foreign Remote Min (INR LPA)'],
              ['cadence_min_sec', 'Min Delay Between Applies (sec)'],
              ['cadence_max_sec', 'Max Delay Between Applies (sec)'],
              ['session_soft_cap', 'Max Applies Per Session'],
            ].map(([k, label]) => (
              <label key={k} className="block space-y-0.5">
                <span className="text-[10px] text-[var(--text-muted)]">{label}</span>
                <input
                  value={settings[k] || ''}
                  onChange={(e) => void saveSetting(k, e.target.value)}
                  className="w-full rounded border border-[var(--border)] bg-[var(--bg-card)] px-2 py-1"
                />
              </label>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
