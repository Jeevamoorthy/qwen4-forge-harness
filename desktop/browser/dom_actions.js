// DOM actions for Qwen4 Forge in-app browser.
// Covers input, textarea, select, checkbox, radio, contenteditable, press, scroll, and bounded wait().
// Note: synthetic DOM events have isTrusted === false.

function dispatchInputEvents(el, win) {
  const Ev = win?.Event || globalThis.Event;
  if (typeof Ev === 'function') {
    el.dispatchEvent?.(new Ev('input', { bubbles: true }));
    el.dispatchEvent?.(new Ev('change', { bubbles: true }));
  }
}

function setNativeValue(el, proto, value) {
  const desc = proto ? Object.getOwnPropertyDescriptor(proto, 'value') : null;
  if (desc?.set) {
    desc.set.call(el, value);
  } else {
    el.value = value;
  }
}

export function performFill(refStore, ref, value, { generation, win = globalThis.window } = {}) {
  const resolved = refStore.resolve(ref, generation);
  if (!resolved.ok) return resolved;
  const el = resolved.el;
  const tag = (el.tagName || '').toLowerCase();
  const type = (el.getAttribute?.('type') || '').toLowerCase();
  const strVal = String(value ?? '');

  el.focus?.();

  if (el.getAttribute?.('contenteditable') === 'true') {
    el.textContent = strVal;
    dispatchInputEvents(el, win);
    return {
      ok: true,
      ref,
      generation: resolved.generation,
      verified_value: String(el.textContent ?? ''),
      trusted: false,
    };
  }

  if (tag === 'select') {
    return performSelect(refStore, ref, [strVal], 'value', { generation, win });
  }

  if (type === 'checkbox' || type === 'radio') {
    const checked = strVal === 'true' || strVal === '1' || strVal === 'on';
    return performCheck(refStore, ref, checked, { generation, win });
  }

  if (tag === 'textarea') {
    setNativeValue(el, win?.HTMLTextAreaElement?.prototype, strVal);
  } else {
    setNativeValue(el, win?.HTMLInputElement?.prototype, strVal);
  }
  dispatchInputEvents(el, win);

  const actual = String(el.value ?? '');
  return {
    ok: true,
    ref,
    generation: resolved.generation,
    verified: actual === strVal,
    verified_value: type === 'password' ? '***' : actual,
    trusted: false,
  };
}

export function performFillForm(refStore, fields = [], opts = {}) {
  const results = [];
  for (const f of fields) {
    results.push(performFill(refStore, f.ref, f.value, opts));
  }
  return {
    ok: results.every((r) => r.ok),
    filled: results.filter((r) => r.ok).length,
    total: fields.length,
    results,
  };
}

export function performSelect(refStore, ref, values = [], by = 'value', { generation, win = globalThis.window } = {}) {
  const resolved = refStore.resolve(ref, generation);
  if (!resolved.ok) return resolved;
  const el = resolved.el;
  const targets = (Array.isArray(values) ? values : [values]).map(String);
  let matched = false;
  for (const opt of el.options || []) {
    const key = by === 'label' ? String(opt.text || opt.label || '') : String(opt.value || '');
    const hit = targets.includes(key) || targets.includes(String(opt.text || ''));
    opt.selected = hit;
    if (hit) {
      el.value = opt.value;
      matched = true;
    }
  }
  if (!matched && targets.length) {
    el.value = targets[0];
  }
  dispatchInputEvents(el, win);
  return { ok: true, ref, generation: resolved.generation, matched, value: el.value, trusted: false };
}

export function performCheck(refStore, ref, checked = true, { generation, win = globalThis.window } = {}) {
  const resolved = refStore.resolve(ref, generation);
  if (!resolved.ok) return resolved;
  const el = resolved.el;
  el.checked = Boolean(checked);
  dispatchInputEvents(el, win);
  return { ok: true, ref, generation: resolved.generation, checked: Boolean(el.checked), trusted: false };
}

export function performClick(refStore, ref, { generation } = {}) {
  const resolved = refStore.resolve(ref, generation);
  if (!resolved.ok) return resolved;
  const el = resolved.el;
  el.scrollIntoView?.({ block: 'center', inline: 'center' });
  el.click?.();
  return { ok: true, ref, generation: resolved.generation, trusted: false };
}

export async function performWait({
  doc = globalThis.document,
  condition = 'load',
  text = '',
  selector = '',
  timeoutMs = 15_000,
  pollMs = 100,
  signal,
} = {}) {
  const deadline = Date.now() + Math.max(100, Math.min(60_000, Number(timeoutMs) || 15_000));
  const check = () => {
    const bodyText = String(doc?.body?.innerText || doc?.body?.textContent || '');
    switch (condition) {
      case 'domcontentloaded':
        return doc.readyState === 'interactive' || doc.readyState === 'complete';
      case 'load':
        return doc.readyState === 'complete';
      case 'text':
        return text ? bodyText.includes(text) : true;
      case 'text_gone':
        return text ? !bodyText.includes(text) : true;
      case 'selector':
        return Boolean(selector && doc.querySelector?.(selector));
      case 'selector_gone':
        return Boolean(selector && !doc.querySelector?.(selector));
      case 'enabled': {
        const el = selector ? doc.querySelector?.(selector) : null;
        return Boolean(el && !el.disabled && el.getAttribute?.('aria-disabled') !== 'true');
      }
      default:
        return doc.readyState === 'complete';
    }
  };

  while (Date.now() <= deadline) {
    if (signal?.aborted) {
      return { ok: false, code: 'CANCELLED', message: 'Wait cancelled.' };
    }
    if (check()) {
      return { ok: true, condition };
    }
    await new Promise((r) => setTimeout(r, pollMs));
  }
  return { ok: false, code: 'TIMEOUT', message: `Timed out waiting for condition "${condition}".` };
}

export function getPageState({ doc = globalThis.document, win = globalThis.window } = {}) {
  const txt = String(doc?.body?.innerText || doc?.body?.textContent || '').slice(0, 2000);
  const blocked = /request blocked|verify you are human|checking your browser|unusual traffic|cloudflare/i.test(txt);
  const login = /sign in to continue|create an account or sign in/i.test(txt) && Boolean(doc.querySelector?.('input[type="password"], input[type="email"]'));
  const loading = doc.readyState === 'loading';
  return {
    url: win?.location?.href || '',
    title: doc.title || '',
    loading,
    status: blocked ? 'blocked' : login ? 'login' : loading ? 'loading' : 'ready',
  };
}

export function extractCards({ doc = globalThis.document, limit = 12 } = {}) {
  const max = Math.max(1, Math.min(30, Number(limit) || 12));
  const nodes = [...(doc.querySelectorAll?.('.job_seen_beacon, li.css-5lfssm, [data-jk], article') || [])];
  const seen = new Set();
  const cards = [];
  for (const card of nodes) {
    if (cards.length >= max) break;
    const linkEl = card.querySelector?.('h2 a, a[data-jk], a.jcs-JobTitle, a[href*="/rc/clk"], a[href*="/viewjob"]');
    const titleEl = card.querySelector?.('h2 a span, h2 a, h2, .jobTitle');
    const title = String(titleEl?.innerText || titleEl?.textContent || linkEl?.innerText || linkEl?.textContent || '').replace(/\s+/g, ' ').trim();
    const company = String(card.querySelector?.('[data-testid="company-name"], .companyName')?.innerText || '').replace(/\s+/g, ' ').trim();
    const location = String(card.querySelector?.('[data-testid="text-location"], .companyLocation')?.innerText || '').replace(/\s+/g, ' ').trim();
    const salary = String(card.querySelector?.('.salary-snippet-container, [data-testid="attribute_snippet_testid"], .metadata.salary-snippet-container')?.innerText || '').replace(/\s+/g, ' ').trim();
    const href = linkEl?.href || linkEl?.getAttribute?.('href') || '';
    const jkMatch = String(href).match(/[?&]jk=([a-f0-9]+)/i);
    const jk = card.getAttribute?.('data-jk') || linkEl?.getAttribute?.('data-jk') || (jkMatch ? jkMatch[1] : '');
    const key = jk || `${title}|${company}`;
    if (!title || seen.has(key)) continue;
    seen.add(key);
    const textAll = String(card.innerText || card.textContent || '');
    cards.push({
      index: cards.length,
      jk,
      title,
      company,
      location,
      salary,
      easily_apply: /easily apply/i.test(textAll),
      link: href,
    });
  }
  return { count: cards.length, cards };
}

export function searchJobs({ query = '', location = '', doc = globalThis.document, win = globalThis.window } = {}) {
  const setBox = (selectors, val) => {
    for (const sel of selectors) {
      const el = doc.querySelector?.(sel);
      if (el) {
        setNativeValue(el, win?.HTMLInputElement?.prototype, String(val));
        dispatchInputEvents(el, win);
        return true;
      }
    }
    return false;
  };
  const qOk = query ? setBox(['input[name="q"]', '#text-input-what', 'input[type="search"]'], query) : false;
  const lOk = location ? setBox(['input[name="l"]', '#text-input-where'], location) : false;
  const btn = [...(doc.querySelectorAll?.('button, input[type="submit"]') || [])].find((b) =>
    /find jobs|search/i.test(String(b.innerText || b.textContent || b.value || ''))
  );
  if (btn) btn.click?.();
  return { ok: Boolean(qOk && btn), q_filled: qOk, l_filled: lOk, clicked: Boolean(btn), url: win?.location?.href || '' };
}

export function applyFilter({ label = '', doc = globalThis.document, win = globalThis.window } = {}) {
  const target = String(label || '').trim().toLowerCase();
  if (!target) return { ok: false, code: 'INVALID_PARAMS', message: 'Missing filter label.' };
  const btn = [...(doc.querySelectorAll?.('button, a[role="button"], [role="option"]') || [])].find((el) => {
    const txt = String(el.innerText || el.textContent || el.getAttribute?.('aria-label') || '').replace(/\s+/g, ' ').trim().toLowerCase();
    return txt === target || txt.includes(target);
  });
  if (!btn) return { ok: false, clicked: false, message: `Filter "${label}" not found.` };
  btn.click?.();
  return { ok: true, clicked: true, label, url: win?.location?.href || '' };
}
