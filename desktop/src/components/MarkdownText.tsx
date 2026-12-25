import { useState } from 'react';
import { LinkText, WebLink } from './WebLinks';
import { Check, Copy } from 'lucide-react';

function renderInline(text: string) {
  const parts = text.split(/(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\(https?:\/\/[^\s)]+\))/g);
  return parts.map((p, i) => {
    const link = p.match(/^\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)$/);
    if (link) return <WebLink key={i} url={link[2]} label={link[1]} />;
    if (p.startsWith('**') && p.endsWith('**')) {
      return (
        <strong key={i} className="font-semibold text-[var(--text)]">
          <LinkText text={p.slice(2, -2)} />
        </strong>
      );
    }
    if (p.startsWith('`') && p.endsWith('`')) {
      return (
        <code
          key={i}
          className="px-1.5 py-0.5 rounded font-mono text-[12px]"
          style={{ background: 'var(--bg-card)', color: 'var(--text)' }}
        >
          <LinkText text={p.slice(1, -1)} />
        </code>
      );
    }
    return <LinkText key={i} text={p} />;
  });
}

function CodeBlock({ lang, code }: { lang: string; code: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="my-2.5 rounded-xl border overflow-hidden" style={{ borderColor: 'var(--border)', background: 'var(--bg-elevated)' }}>
      <div className="flex items-center justify-between px-3 py-1.5 border-b text-[11px] text-[var(--text-dim)]" style={{ borderColor: 'var(--border)' }}>
        <span className="font-mono">{lang || 'text'}</span>
        <button
          onClick={() => {
            navigator.clipboard.writeText(code).catch(() => {});
            setCopied(true);
            setTimeout(() => setCopied(false), 1200);
          }}
          className="pressable inline-flex items-center gap-1 hover:text-[var(--text)]"
        >
          {copied ? <Check className="w-3 h-3 text-[var(--success)]" /> : <Copy className="w-3 h-3" />}
          <span>{copied ? 'Copied' : 'Copy'}</span>
        </button>
      </div>
      <pre className="p-3 overflow-x-auto text-[12px] leading-relaxed font-mono select-text">
        <code>{code}</code>
      </pre>
    </div>
  );
}

export function MarkdownText({ text }: { text: string }) {
  const segments = text.split(/(```[\w+-]*\n[\s\S]*?```)/g);
  return (
    <div className="space-y-1.5 text-[13.5px] leading-[1.6] text-[var(--text)] select-text">
      {segments.map((seg, si) => {
        const fence = seg.match(/^```([\w+-]*)\n([\s\S]*?)```$/);
        if (fence) {
          return <CodeBlock key={si} lang={fence[1]} code={fence[2].replace(/\n$/, '')} />;
        }
        const lines = seg.split('\n');
        return (
          <div key={si} className="space-y-1">
            {lines.map((line, li) => {
              const t = line.trim();
              if (!t) return <div key={li} className="h-1" />;
              if (t.startsWith('### ')) return <h3 key={li} className="font-semibold text-[14px] pt-1 heading-tight">{renderInline(t.slice(4))}</h3>;
              if (t.startsWith('## ')) return <h2 key={li} className="font-semibold text-[15px] pt-1.5 heading-tight">{renderInline(t.slice(3))}</h2>;
              if (t.startsWith('# ')) return <h1 key={li} className="font-semibold text-[16px] pt-1.5 heading-tight">{renderInline(t.slice(2))}</h1>;
              if (/^[-*]\s+/.test(t)) {
                return (
                  <div key={li} className="flex gap-2 pl-1">
                    <span className="text-[var(--text-dim)]">•</span>
                    <span className="flex-1">{renderInline(t.replace(/^[-*]\s+/, ''))}</span>
                  </div>
                );
              }
              return <p key={li} className="m-0 break-words">{renderInline(line)}</p>;
            })}
          </div>
        );
      })}
    </div>
  );
}
