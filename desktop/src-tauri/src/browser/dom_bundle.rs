use std::sync::OnceLock;

const DOM_REFS_JS: &str = include_str!("../../../browser/dom_refs.js");
const DOM_SNAPSHOT_JS: &str = include_str!("../../../browser/dom_snapshot.js");
const DOM_ACTIONS_JS: &str = include_str!("../../../browser/dom_actions.js");

fn strip_esm(src: &str) -> String {
    src.lines()
        .filter(|line| !line.trim_start().starts_with("import "))
        .map(|line| {
            if let Some(rest) = line.strip_prefix("export ") {
                rest
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Idempotent DOM automation bundle injected into every native WebView2 tab.
pub fn injected_dom_js() -> &'static str {
    static JS: OnceLock<String> = OnceLock::new();
    JS.get_or_init(|| {
        let refs = strip_esm(DOM_REFS_JS);
        let snap = strip_esm(DOM_SNAPSHOT_JS);
        let acts = strip_esm(DOM_ACTIONS_JS);
        format!(
            "(() => {{\n\
              if (window.__forgeDomReady) return true;\n\
              {refs}\n\
              {snap}\n\
              {acts}\n\
              const store = createRefStore(window);\n\
              window.__forgeDom = {{\n\
                store,\n\
                snapshot: (opts) => takeSnapshot(store, opts),\n\
                find: (query) => findInSnapshot(store, query),\n\
                fill: (ref, value, opts) => performFill(store, ref, value, opts),\n\
                fill_form: (fields, opts) => performFillForm(store, fields, opts),\n\
                select: (ref, values, by, opts) => performSelect(store, ref, values, by, opts),\n\
                check: (ref, checked, opts) => performCheck(store, ref, checked, opts),\n\
                click: (ref, opts) => performClick(store, ref, opts),\n\
                wait: (opts) => performWait(opts),\n\
                page_state: () => getPageState(),\n\
                extract_cards: (opts) => extractCards(opts),\n\
                search_jobs: (opts) => searchJobs(opts),\n\
                apply_filter: (opts) => applyFilter(opts),\n\
              }};\n\
              window.__forgeDomReady = true;\n\
              return true;\n\
            }})();"
        )
    })
}
