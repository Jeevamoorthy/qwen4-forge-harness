import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));

/**
 * Assemble the DOM automation modules into a single idempotent script
 * suitable for WebView2 eval injection.
 */
export function buildInjectedScript() {
  const stripExports = (src) =>
    src.replace(/^\s*export\s+/gm, '').replace(/^\s*import\s+.*;\s*$/gm, '');

  const refs = stripExports(readFileSync(join(__dirname, 'dom_refs.js'), 'utf8'));
  const snap = stripExports(readFileSync(join(__dirname, 'dom_snapshot.js'), 'utf8'));
  const acts = stripExports(readFileSync(join(__dirname, 'dom_actions.js'), 'utf8'));

  return `(() => {
    if (window.__forgeDomReady) return true;
    ${refs}
    ${snap}
    ${acts}
    const store = createRefStore(window);
    window.__forgeDom = {
      store,
      snapshot: (opts) => takeSnapshot(store, opts),
      find: (query) => findInSnapshot(store, query),
      fill: (ref, value, opts) => performFill(store, ref, value, opts),
      fill_form: (fields, opts) => performFillForm(store, fields, opts),
      select: (ref, values, by, opts) => performSelect(store, ref, values, by, opts),
      check: (ref, checked, opts) => performCheck(store, ref, checked, opts),
      click: (ref, opts) => performClick(store, ref, opts),
      wait: (opts) => performWait(opts),
      page_state: () => getPageState(),
      extract_cards: (opts) => extractCards(opts),
      search_jobs: (opts) => searchJobs(opts),
      apply_filter: (opts) => applyFilter(opts),
    };
    window.__forgeDomReady = true;
    return true;
  })();`;
}
