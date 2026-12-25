import { useEffect, useState } from 'react';
import { Boxes, Cpu, Plug, SlidersHorizontal, Trash2, X } from 'lucide-react';
import { api } from '../lib/api';
import type { McpServerInfo, ModelInfo, ThemeMode } from '../lib/types';

type Tab = 'models' | 'plugins' | 'mcp' | 'general';

export function SettingsModal({
  open,
  initialTab = 'models',
  themeMode,
  showTps,
  onThemeChange,
  onShowTpsChange,
  onClose,
  onModelSwitched,
}: {
  open: boolean;
  initialTab?: Tab;
  themeMode: ThemeMode;
  showTps: boolean;
  onThemeChange: (m: ThemeMode) => void;
  onShowTpsChange: (v: boolean) => void;
  onClose: () => void;
  onModelSwitched: (file: string) => void;
}) {
  const [tab, setTab] = useState<Tab>(initialTab);
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [ctx, setCtx] = useState(65536);
  const vision = true;
  const [switching, setSwitching] = useState<string | null>(null);
  const [switchError, setSwitchError] = useState('');
  const [plugins, setPlugins] = useState<Array<{ name: string; description?: string }>>([]);
  const [pluginUrl, setPluginUrl] = useState('');
  const [installing, setInstalling] = useState(false);
  const [mcp, setMcp] = useState<McpServerInfo[]>([]);
  const [qeeStats, setQeeStats] = useState<Record<string, unknown>>({});

  const loadAll = () => {
    api.models().then((r) => setModels(r.models ?? [])).catch(() => {});
    api.plugins().then((r) => setPlugins(r.plugins ?? [])).catch(() => {});
    api.mcpServers().then((r) => {
      setMcp(r.servers ?? []);
      setQeeStats(r.qee ?? {});
    }).catch(() => {});
  };

  useEffect(() => {
    if (!open) return;
    setTab(initialTab);
    loadAll();
  }, [open, initialTab]);

  if (!open) return null;

  const nav: Array<{ id: Tab; label: string; icon: typeof Cpu }> = [
    { id: 'models', label: 'Models', icon: Cpu },
    { id: 'plugins', label: 'Plugins', icon: Boxes },
    { id: 'mcp', label: 'MCP', icon: Plug },
    { id: 'general', label: 'General', icon: SlidersHorizontal },
  ];

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4"
      style={{ background: 'rgba(0,0,0,0.55)', backdropFilter: 'blur(6px)' }}
      onClick={onClose}
    >
      <div
        className="w-full max-w-2xl h-[500px] rounded-2xl border flex overflow-hidden shadow-2xl"
        style={{ background: 'var(--bg-elevated)', borderColor: 'var(--border-strong)' }}
        onClick={(e) => e.stopPropagation()}
      >
        {/* Left Nav */}
        <div className="w-44 shrink-0 border-r p-3 flex flex-col gap-1" style={{ borderColor: 'var(--border)', background: 'var(--bg)' }}>
          <div className="px-2 pb-2 text-[12.5px] font-semibold heading-tight">Settings</div>
          {nav.map((item) => {
            const Icon = item.icon;
            const act = tab === item.id;
            return (
              <button
                key={item.id}
                onClick={() => setTab(item.id)}
                className={`pressable flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[12.5px] text-left ${
                  act ? 'bg-[var(--bg-active)] text-[var(--text)] font-medium' : 'text-[var(--text-muted)] hover:bg-[var(--bg-hover)]'
                }`}
              >
                <Icon className="w-3.5 h-3.5" />
                {item.label}
              </button>
            );
          })}
        </div>

        {/* Content */}
        <div className="flex-1 flex flex-col min-w-0">
          <div className="h-11 px-4 border-b flex items-center justify-between shrink-0" style={{ borderColor: 'var(--border)' }}>
            <span className="text-[13px] font-medium capitalize">{tab}</span>
            <button onClick={onClose} className="pressable p-1 rounded-md hover:bg-[var(--bg-hover)] text-[var(--text-dim)]">
              <X className="w-4 h-4" />
            </button>
          </div>

          <div className="flex-1 overflow-auto p-4 space-y-3 text-[12.5px]">
            {tab === 'models' && (
              <>
                <div className="flex items-center gap-3 pb-2 border-b text-[12px]" style={{ borderColor: 'var(--border)' }}>
                  <label className="flex items-center gap-1.5 text-[var(--text-muted)]">
                    Context
                    <select
                      value={ctx}
                      onChange={(e) => setCtx(Number(e.target.value))}
                      className="px-2 py-1 rounded-md border bg-[var(--bg)] outline-none"
                      style={{ borderColor: 'var(--border-strong)' }}
                    >
                      <option value={16384}>16K</option>
                      <option value={65536}>64K</option>
                      <option value={131072}>128K</option>
                    </select>
                  </label>
                  <label className="flex items-center gap-1.5 text-[var(--text-muted)] cursor-pointer">
                    <input type="checkbox" checked={vision} readOnly />
                    Load vision (`mmproj`)
                  </label>
                </div>

                <div className="space-y-2">
                  {models.map((m) => (
                    <div
                      key={m.file}
                      className="p-3 rounded-xl border flex items-center justify-between gap-3"
                      style={{
                        borderColor: m.active ? 'var(--accent)' : 'var(--border)',
                        background: 'var(--bg)',
                      }}
                    >
                      <div className="min-w-0">
                        <div className="font-medium truncate flex items-center gap-2">
                          <span className="truncate">{m.name}</span>
                          {m.active && (
                            <span className="text-[10px] px-1.5 py-0.5 rounded-full" style={{ background: 'var(--accent-soft)', color: 'var(--accent)' }}>
                              Active
                            </span>
                          )}
                        </div>
                        <div className="text-[11px] text-[var(--text-dim)] tabular mt-0.5">
                          {m.size_gb} GB · {m.kind} {m.mmproj ? '· Vision ready' : ''}
                        </div>
                      </div>
                      <button
                        disabled={switching !== null}
                        onClick={async () => {
                          setSwitching(m.file);
                          setSwitchError('');
                          try {
                            await api.switchModel({ file: m.file, ctx, vision, mmproj: m.mmproj });
                            onModelSwitched(m.file);
                            setTimeout(loadAll, 800);
                          } catch (e) {
                            setSwitchError(String(e));
                          } finally {
                            setTimeout(() => setSwitching(null), 1500);
                          }
                        }}
                        className="pressable shrink-0 px-3 py-1.5 rounded-lg text-[11.5px] font-medium border hover:bg-[var(--bg-hover)] disabled:opacity-40"
                        style={{
                          borderColor: 'var(--border-strong)',
                          background: m.active ? 'var(--bg-active)' : 'var(--send-bg)',
                          color: m.active ? 'var(--text)' : 'var(--send-fg)',
                        }}
                      >
                        {switching === m.file ? 'Switching...' : m.active ? 'Reload' : 'Switch'}
                      </button>
                    </div>
                  ))}
                  {switchError && <div role="alert" className="text-xs text-red-400 whitespace-pre-wrap">{switchError}</div>}
                  {!models.length && <div className="text-[var(--text-dim)]">No `.gguf` models found in workspace root.</div>}
                </div>
              </>
            )}

            {tab === 'plugins' && (
              <>
                <form
                  className="flex gap-2"
                  onSubmit={async (e) => {
                    e.preventDefault();
                    if (!pluginUrl.trim()) return;
                    setInstalling(true);
                    try {
                      await api.installPlugin(pluginUrl.trim());
                      setPluginUrl('');
                      loadAll();
                    } finally {
                      setInstalling(false);
                    }
                  }}
                >
                  <input
                    value={pluginUrl}
                    onChange={(e) => setPluginUrl(e.target.value)}
                    placeholder="https://github.com/owner/repo"
                    className="flex-1 px-2.5 py-1.5 rounded-lg border bg-[var(--bg)] outline-none text-[12px]"
                    style={{ borderColor: 'var(--border-strong)' }}
                  />
                  <button
                    disabled={installing}
                    className="pressable px-3 py-1.5 rounded-lg text-[12px] font-medium"
                    style={{ background: 'var(--send-bg)', color: 'var(--send-fg)' }}
                  >
                    {installing ? 'Installing...' : 'Install'}
                  </button>
                </form>

                <div className="space-y-1.5">
                  {plugins.map((p) => (
                    <div
                      key={p.name}
                      className="px-3 py-2 rounded-xl border flex items-center justify-between gap-2"
                      style={{ borderColor: 'var(--border)', background: 'var(--bg)' }}
                    >
                      <div className="min-w-0">
                        <div className="font-mono text-[12px]">/{p.name}</div>
                        <div className="text-[11px] text-[var(--text-dim)] truncate">{p.description || 'Installed plugin'}</div>
                      </div>
                      <button
                        onClick={async () => {
                          await api.removePlugin(p.name);
                          loadAll();
                        }}
                        className="pressable p-1.5 rounded hover:bg-[var(--bg-hover)] text-[var(--text-dim)] hover:text-[var(--danger)]"
                        title="Remove plugin"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  ))}
                  {!plugins.length && <div className="text-[var(--text-dim)]">No plugins installed yet. Paste a GitHub URL above.</div>}
                </div>
              </>
            )}

            {tab === 'mcp' && (
              <div className="space-y-2">
                {mcp.map((s) => (
                  <div
                    key={s.name}
                    className="p-3 rounded-xl border"
                    style={{ borderColor: 'var(--border)', background: 'var(--bg)' }}
                  >
                    <div className="flex items-center justify-between">
                      <span className="font-medium">{s.name}</span>
                      <span className="text-[10.5px] px-1.5 py-0.5 rounded-full" style={{ background: 'var(--bg-active)', color: 'var(--success)' }}>
                        Configured
                      </span>
                    </div>
                    <div className="text-[11px] font-mono text-[var(--text-dim)] mt-1 truncate">
                      {s.command} {(s.args ?? []).join(' ')}
                    </div>
                  </div>
                ))}
                <div className="pt-2 border-t text-[11px] text-[var(--text-dim)] font-mono" style={{ borderColor: 'var(--border)' }}>
                  QEE: {JSON.stringify(qeeStats)}
                </div>
              </div>
            )}

            {tab === 'general' && (
              <div className="space-y-3">
                <div className="flex items-center justify-between p-3 rounded-xl border" style={{ borderColor: 'var(--border)', background: 'var(--bg)' }}>
                  <div>
                    <div className="font-medium">Show tokens/sec</div>
                    <div className="text-[11px] text-[var(--text-dim)]">Display live tok/s in header and under replies</div>
                  </div>
                  <input
                    type="checkbox"
                    checked={showTps}
                    onChange={(e) => onShowTpsChange(e.target.checked)}
                    className="w-4 h-4 cursor-pointer accent-[#d96b43]"
                  />
                </div>

                <div className="flex items-center justify-between p-3 rounded-xl border" style={{ borderColor: 'var(--border)', background: 'var(--bg)' }}>
                  <div>
                    <div className="font-medium">Theme</div>
                    <div className="text-[11px] text-[var(--text-dim)]">Switch between matte dark, Codex light, or system</div>
                  </div>
                  <select
                    value={themeMode}
                    onChange={(e) => onThemeChange(e.target.value as ThemeMode)}
                    className="px-2.5 py-1 rounded-md border bg-[var(--bg-elevated)] outline-none"
                    style={{ borderColor: 'var(--border-strong)' }}
                  >
                    <option value="dark">Dark</option>
                    <option value="light">Light</option>
                    <option value="system">System</option>
                  </select>
                </div>

                <div className="flex items-center justify-between p-3 rounded-xl border" style={{ borderColor: 'var(--border)', background: 'var(--bg)' }}>
                  <div>
                    <div className="font-medium">Stop inference engine</div>
                    <div className="text-[11px] text-[var(--text-dim)]">Unloads llama-server and frees VRAM/RAM</div>
                  </div>
                  <button
                    onClick={() => api.engineStop()}
                    className="pressable px-3 py-1.5 rounded-lg text-[11.5px] border hover:bg-[var(--bg-hover)] text-[var(--danger)]"
                    style={{ borderColor: 'var(--border-strong)' }}
                  >
                    Stop engine
                  </button>
                </div>
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
