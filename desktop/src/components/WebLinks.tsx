
export function openWebPreview(url: string) {
  window.dispatchEvent(new CustomEvent('forge-open-web', { detail: url }));
}

export function WebLink({ url, label }: { url: string; label?: string }) {
  return <a href={url} className="underline text-[var(--accent)] break-all" onClick={e => {
    e.preventDefault(); openWebPreview(url);
  }}>{label || url}</a>;
}

export function LinkText({ text }: { text: string }) {
  return <>{text.split(/(https?:\/\/[^\s<>]+)/g).map((part, i) => {
    if (!/^https?:\/\//i.test(part)) return <span key={i}>{part}</span>;
    const url = part.replace(/[.,!?:;)\]]+$/, '');
    return <span key={i}><WebLink url={url} />{part.slice(url.length)}</span>;
  })}</>;
}
