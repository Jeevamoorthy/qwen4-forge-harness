import { useCallback, useEffect, useState } from 'react';
import { FileDown, RefreshCw, Save, Sparkles, Upload } from 'lucide-react';

type Profile = Record<string, any>;
type TemplateId = 'classic_ats' | 'modern_ai' | 'fresher_impact';

const TEMPLATES: { id: TemplateId; label: string; desc: string }[] = [
  { id: 'classic_ats', label: 'Classic ATS', desc: 'Single-column SWE / highest parse rate' },
  { id: 'modern_ai', label: 'Modern AI', desc: 'Clean sans + slate accent for startups' },
  { id: 'fresher_impact', label: 'Fresher Impact', desc: 'Projects & education elevated, 1-page fit' },
];

export function ResumeStudioPane() {
  const [profile, setProfile] = useState<Profile | null>(null);
  const [template, setTemplate] = useState<TemplateId>('classic_ats');
  const [jdText, setJdText] = useState('');
  const [ats, setAts] = useState<any>(null);
  const [status, setStatus] = useState('');
  const [busy, setBusy] = useState(false);

  const loadMaster = useCallback(async () => {
    setBusy(true);
    try {
      const res = await fetch('/api/resume/master');
      if (res.ok) setProfile(await res.json());
      else setStatus('Could not load master resume.');
    } catch (e) {
      setStatus(String(e));
    } finally {
      setBusy(false);
    }
  }, []);

  useEffect(() => {
    void loadMaster();
  }, [loadMaster]);

  const saveMaster = async () => {
    if (!profile) return;
    setBusy(true);
    setStatus('Saving...');
    try {
      const res = await fetch('/api/resume/master', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(profile),
      });
      setStatus(res.ok ? 'Saved master_profile.json' : await res.text());
    } finally {
      setBusy(false);
    }
  };

  const importDefaultPdf = async () => {
    setBusy(true);
    setStatus('Importing PDF...');
    try {
      const res = await fetch('/api/resume/import', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ use_default: true }),
      });
      const data = await res.json();
      setStatus(res.ok ? `Imported ${data.char_count} chars from default PDF.` : data.error || 'Import failed.');
    } finally {
      setBusy(false);
    }
  };

  const scoreAgainstJd = async () => {
    if (!profile) return;
    setBusy(true);
    try {
      const res = await fetch('/api/resume/score', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ profile, jd_text: jdText }),
      });
      if (res.ok) setAts(await res.json());
      else setStatus(await res.text());
    } finally {
      setBusy(false);
    }
  };

  const exportPdf = async () => {
    if (!profile) return;
    setBusy(true);
    setStatus('Rendering ATS PDF via Chromium...');
    try {
      const res = await fetch('/api/resume/export', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          profile,
          template,
          jd_text: jdText,
          one_page: true,
        }),
      });
      const data = await res.json();
      if (res.ok) {
        setStatus(`Exported ${data.pdf_path} (${Math.round((data.bytes || 0) / 1024)} KB, ~${data.pages_estimate || 1} page)`);
      } else {
        setStatus(data.error || 'Export failed.');
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="h-full min-h-0 flex flex-col text-xs" style={{ background: 'var(--bg)' }}>
      <div className="flex flex-wrap items-center gap-2 px-3 py-2 border-b shrink-0" style={{ borderColor: 'var(--border)' }}>
        <span className="font-semibold text-[var(--text)]">ATS Resume Studio</span>
        <button onClick={() => void importDefaultPdf()} disabled={busy} className="flex items-center gap-1 px-2 py-1 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)]">
          <Upload size={12} /> Default PDF
        </button>
        <button onClick={() => void saveMaster()} disabled={busy} className="flex items-center gap-1 px-2 py-1 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)]">
          <Save size={12} /> Save
        </button>
        <button onClick={() => void exportPdf()} disabled={busy} className="flex items-center gap-1 px-2 py-1 rounded bg-emerald-600 text-white hover:bg-emerald-500 ml-auto">
          <FileDown size={12} /> Export ATS PDF
        </button>
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto p-3 space-y-3">
        {status && <div className="px-2.5 py-1.5 rounded border border-[var(--border)] bg-[var(--bg-card)] text-[var(--text-muted)]">{status}</div>}

        <div className="grid grid-cols-3 gap-2">
          {TEMPLATES.map((t) => (
            <button
              key={t.id}
              onClick={() => setTemplate(t.id)}
              className={`text-left p-2 rounded border ${template === t.id ? 'border-emerald-500 bg-emerald-500/10' : 'border-[var(--border)] bg-[var(--bg-card)] hover:bg-[var(--bg-hover)]'}`}
            >
              <div className="font-semibold text-[var(--text)]">{t.label}</div>
              <div className="text-[10px] text-[var(--text-muted)] mt-0.5">{t.desc}</div>
            </button>
          ))}
        </div>

        <div className="space-y-1.5">
          <div className="flex items-center justify-between">
            <label className="font-medium text-[var(--text-muted)]">Target Job Description (for ATS score & project matching)</label>
            <button onClick={() => void scoreAgainstJd()} disabled={busy} className="flex items-center gap-1 px-2 py-0.5 rounded border border-[var(--border-strong)] hover:bg-[var(--bg-hover)]">
              <Sparkles size={11} /> Check ATS
            </button>
          </div>
          <textarea
            value={jdText}
            onChange={(e) => setJdText(e.target.value)}
            placeholder="Paste job description here..."
            rows={4}
            className="w-full rounded border border-[var(--border)] bg-[var(--bg-card)] p-2 text-xs text-[var(--text)]"
          />
        </div>

        {ats && (
          <div className="p-2.5 rounded border border-[var(--border)] bg-[var(--bg-card)] space-y-1.5">
            <div className="flex items-center justify-between">
              <span className="font-semibold">ATS Score: {ats.score}/100</span>
              <span className="text-[10px] text-[var(--text-muted)]">Keyword match: {ats.keyword_match_pct}%</span>
            </div>
            {Array.isArray(ats.missing_keywords) && ats.missing_keywords.length > 0 && (
              <div className="text-[11px] text-amber-400">Missing: {ats.missing_keywords.slice(0, 12).join(', ')}</div>
            )}
            {ats.writing_lint && (
              <div className="text-[11px] text-[var(--text-muted)]">Writing lint: {ats.writing_lint.score}/100 ({ats.writing_lint.ok ? 'clean human copy' : 'review cliché warnings'})</div>
            )}
          </div>
        )}

        {profile ? (
          <div className="space-y-2">
            <div className="grid grid-cols-2 gap-2">
              <input value={profile.name || ''} onChange={(e) => setProfile({ ...profile, name: e.target.value })} placeholder="Full name" className="rounded border border-[var(--border)] bg-[var(--bg-card)] px-2 py-1" />
              <input value={profile.headline || ''} onChange={(e) => setProfile({ ...profile, headline: e.target.value })} placeholder="Headline" className="rounded border border-[var(--border)] bg-[var(--bg-card)] px-2 py-1" />
              <input value={profile.github || ''} onChange={(e) => setProfile({ ...profile, github: e.target.value })} placeholder="GitHub URL" className="rounded border border-[var(--border)] bg-[var(--bg-card)] px-2 py-1" />
              <input value={profile.linkedin || ''} onChange={(e) => setProfile({ ...profile, linkedin: e.target.value })} placeholder="LinkedIn URL" className="rounded border border-[var(--border)] bg-[var(--bg-card)] px-2 py-1" />
            </div>
            <textarea
              value={profile.summary || ''}
              onChange={(e) => setProfile({ ...profile, summary: e.target.value })}
              rows={3}
              placeholder="Direct, fact-grounded summary..."
              className="w-full rounded border border-[var(--border)] bg-[var(--bg-card)] p-2"
            />
            <details className="rounded border border-[var(--border)] bg-[var(--bg-card)] p-2">
              <summary className="cursor-pointer font-medium">Edit raw structured JSON (experience, projects, skills)</summary>
              <textarea
                value={JSON.stringify(profile, null, 2)}
                onChange={(e) => {
                  try { setProfile(JSON.parse(e.target.value)); } catch {}
                }}
                rows={14}
                className="w-full mt-2 rounded border border-[var(--border)] bg-[var(--bg)] p-2 font-mono text-[10px]"
              />
            </details>
          </div>
        ) : (
          <button onClick={() => void loadMaster()} className="flex items-center gap-1 px-2 py-1 rounded border">
            <RefreshCw size={12} /> Reload Master Profile
          </button>
        )}
      </div>
    </div>
  );
}
