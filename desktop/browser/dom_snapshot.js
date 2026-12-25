// Modal-first, generation-aware DOM snapshot & search engine.
// Supports HTML controls, ARIA roles, contenteditable, accessible Shadow DOM, and same-origin iframes.

const INTERACTIVE_SELECTOR = [
  'a[href]',
  'button',
  'input',
  'textarea',
  'select',
  'summary',
  '[contenteditable="true"]',
  '[role="button"]',
  '[role="link"]',
  '[role="textbox"]',
  '[role="checkbox"]',
  '[role="radio"]',
  '[role="combobox"]',
  '[role="option"]',
  '[role="menuitem"]',
  '[role="tab"]',
].join(',');

function inferRole(el) {
  const explicit = el.getAttribute?.('role');
  if (explicit) return explicit;
  const tag = (el.tagName || '').toLowerCase();
  if (tag === 'a') return 'link';
  if (tag === 'button' || tag === 'summary') return 'button';
  if (tag === 'textarea') return 'textbox';
  if (tag === 'select') return 'combobox';
  if (tag === 'input') {
    const type = (el.getAttribute?.('type') || 'text').toLowerCase();
    if (type === 'checkbox') return 'checkbox';
    if (type === 'radio') return 'radio';
    if (type === 'submit' || type === 'button' || type === 'reset') return 'button';
    return 'textbox';
  }
  if (el.getAttribute?.('contenteditable') === 'true') return 'textbox';
  return tag || 'element';
}

function getAccessibleName(el) {
  const raw =
    el.getAttribute?.('aria-label') ||
    el.innerText ||
    el.textContent ||
    el.getAttribute?.('placeholder') ||
    el.getAttribute?.('title') ||
    el.getAttribute?.('name') ||
    '';
  return String(raw).replace(/\s+/g, ' ').trim().slice(0, 120);
}

function isVisible(el, win) {
  if (!el || typeof el.getBoundingClientRect !== 'function') return true;
  const r = el.getBoundingClientRect();
  if (r.width <= 0 || r.height <= 0) return false;
  if (win && typeof win.getComputedStyle === 'function') {
    const st = win.getComputedStyle(el);
    if (st.visibility === 'hidden' || st.display === 'none' || Number(st.opacity) === 0) return false;
  }
  return true;
}

function isObscured(el, doc) {
  if (!doc || typeof doc.elementFromPoint !== 'function' || typeof el.getBoundingClientRect !== 'function') {
    return false;
  }
  const r = el.getBoundingClientRect();
  const cx = r.left + r.width / 2;
  const cy = r.top + r.height / 2;
  if (cx < 0 || cy < 0) return false;
  const top = doc.elementFromPoint(cx, cy);
  if (!top) return false;
  return top !== el && !el.contains?.(top) && !top.contains?.(el);
}

function collectRoots(doc, seenRoots = new Set(), out = []) {
  if (!doc || seenRoots.has(doc)) return out;
  seenRoots.add(doc);
  out.push(doc);

  // Accessible open Shadow DOM roots.
  const all = doc.querySelectorAll?.('*') || [];
  for (const el of all) {
    if (el.shadowRoot && !seenRoots.has(el.shadowRoot)) {
      collectRoots(el.shadowRoot, seenRoots, out);
    }
    if ((el.tagName || '').toLowerCase() === 'iframe') {
      try {
        if (el.contentDocument && !seenRoots.has(el.contentDocument)) {
          collectRoots(el.contentDocument, seenRoots, out);
        }
      } catch {
        // Cross-origin iframe: skip safely.
      }
    }
  }
  return out;
}

export function takeSnapshot(refStore, {
  doc = globalThis.document,
  win = globalThis.window,
  tab_id = '',
  maxElements = 120,
  maxTextBytes = 12_000,
} = {}) {
  const generation = refStore.beginGeneration();
  const elements = [];
  const seen = new Set();
  let truncated = false;

  const dialogs = [...(doc.querySelectorAll?.('[role="dialog"],[aria-modal="true"]') || [])].filter((d) =>
    isVisible(d, win)
  );
  const activeModal = dialogs.at(-1) || null;

  const pushEl = (el, inModal) => {
    if (seen.has(el)) return;
    if (elements.length >= maxElements) {
      truncated = true;
      return;
    }
    const tag = (el.tagName || '').toLowerCase();
    const type = (el.getAttribute?.('type') || '').toLowerCase();
    const visible = isVisible(el, win);
    if (!visible) return;
    const role = inferRole(el);
    const name = getAccessibleName(el);
    if (!name && tag !== 'input' && tag !== 'textarea' && tag !== 'select') return;

    seen.add(el);
    const ref = refStore.register(el);
    const entry = {
      ref,
      role,
      name,
      enabled: !el.disabled && el.getAttribute?.('aria-disabled') !== 'true',
      visible,
      obscured: isObscured(el, doc),
      in_modal: Boolean(inModal),
    };

    // Never expose password values in snapshots.
    if (type === 'password') {
      entry.value = el.value ? '***' : '';
    } else if (tag === 'input' || tag === 'textarea' || tag === 'select') {
      if (type === 'checkbox' || type === 'radio') {
        entry.checked = Boolean(el.checked);
      } else {
        entry.value = String(el.value ?? '').slice(0, 200);
      }
    } else if (el.getAttribute?.('contenteditable') === 'true') {
      entry.value = String(el.textContent ?? '').slice(0, 200);
    }

    elements.push(entry);
  };

  if (activeModal) {
    for (const el of activeModal.querySelectorAll?.(INTERACTIVE_SELECTOR) || []) {
      pushEl(el, true);
    }
  }

  for (const root of collectRoots(doc)) {
    for (const el of root.querySelectorAll?.(INTERACTIVE_SELECTOR) || []) {
      pushEl(el, false);
    }
  }

  const rawText = String(doc.body?.innerText || doc.body?.textContent || '').replace(/\n{3,}/g, '\n\n');
  const text = rawText.length > maxTextBytes ? rawText.slice(0, maxTextBytes) : rawText;
  if (rawText.length > maxTextBytes) truncated = true;

  const snapshot = {
    tab_id,
    generation,
    url: win?.location?.href || '',
    title: doc.title || '',
    loading: doc.readyState === 'loading',
    truncated,
    elements,
    text,
  };
  refStore.saveSnapshot(snapshot);
  return snapshot;
}

export function findInSnapshot(refStore, query) {
  const snap = refStore.getLastSnapshot();
  if (!snap) {
    return { found: false, generation: refStore.generation, matches: [] };
  }
  const q = String(query || '').trim().toLowerCase();
  if (!q) {
    return { found: false, generation: snap.generation, matches: [] };
  }
  const matches = [];
  for (const el of snap.elements) {
    const hay = `${el.name || ''} ${el.role || ''} ${el.value || ''}`.toLowerCase();
    if (hay.includes(q)) {
      matches.push({
        ref: el.ref,
        role: el.role,
        name: el.name,
        snippet: `${el.role} "${el.name}"${el.value ? ` = ${el.value}` : ''}`,
      });
    }
  }
  return {
    found: matches.length > 0,
    generation: snap.generation,
    matches,
    ...(matches.length ? { ref: matches[0].ref } : {}),
  };
}
