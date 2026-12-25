import { ArrowLeft, ArrowRight, ExternalLink, RefreshCw } from 'lucide-react';

export function BrowserToolbar({
  address,
  onAddressChange,
  onSubmit,
  onBack,
  onForward,
  onReload,
  badgeLabel,
  badgeActive,
  externalUrl,
}: {
  address: string;
  onAddressChange: (next: string) => void;
  onSubmit: () => void;
  onBack: () => void;
  onForward: () => void;
  onReload: () => void;
  badgeLabel: string;
  badgeActive: boolean;
  externalUrl?: string;
}) {
  return (
    <div className="flex items-center gap-1 px-2 py-2 border-b shrink-0" style={{ borderColor: 'var(--border)' }}>
      <button title="Back" onClick={onBack} className="p-1"><ArrowLeft size={15} /></button>
      <button title="Forward" onClick={onForward} className="p-1"><ArrowRight size={15} /></button>
      <button title="Refresh" onClick={onReload} className="p-1"><RefreshCw size={15} /></button>
      <form className="flex-1 min-w-0" onSubmit={(e) => { e.preventDefault(); onSubmit(); }}>
        <input
          aria-label="Browser address"
          value={address}
          onChange={(e) => onAddressChange(e.target.value)}
          className="w-full rounded border px-2 py-1 text-xs bg-[var(--bg-card)]"
        />
      </form>
      <span
        className={`px-1.5 py-0.5 rounded text-[10px] font-medium shrink-0 ${
          badgeActive ? 'bg-emerald-500/15 text-emerald-400' : 'bg-[var(--bg-hover)] text-[var(--text-muted)]'
        }`}
      >
        {badgeLabel}
      </span>
      {externalUrl && /^https?:/.test(externalUrl) && (
        <a href={externalUrl} target="_blank" rel="noreferrer" title="Open in external browser" className="p-1">
          <ExternalLink size={15} />
        </a>
      )}
    </div>
  );
}
