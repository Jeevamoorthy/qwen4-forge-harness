/**
 * Public OpenCode-compatible `tools.browser.*` SDK.
 * Convention: public JS uses `tabID`; internal RPC uses `tab_id`.
 */
export function createBrowserSdk(rpc) {
  return {
    tabs: {
      open: ({ url, reuse = false } = {}) => rpc('tabs.open', { params: { url, reuse } }),
      list: async () => {
        const res = await rpc('tabs.list');
        return Array.isArray(res) ? res : [];
      },
      focus: ({ tabID } = {}) => rpc('tabs.focus', { tabID }),
      close: ({ tabID } = {}) => rpc('tabs.close', { tabID }),
    },
    navigation: {
      navigate: ({ tabID, url } = {}) => rpc('navigation.navigate', { tabID, params: { url } }),
      back: ({ tabID } = {}) => rpc('navigation.back', { tabID }),
      forward: ({ tabID } = {}) => rpc('navigation.forward', { tabID }),
      reload: ({ tabID } = {}) => rpc('navigation.reload', { tabID }),
      stop: ({ tabID } = {}) => rpc('navigation.stop', { tabID }),
    },
    console: ({ tabID } = {}) => rpc('browser.console', { tabID }),
    frames: ({ tabID } = {}) => rpc('browser.frames', { tabID }),
    network: {
      list: ({ tabID } = {}) => rpc('browser.network.list', { tabID }),
      get: ({ tabID, requestID } = {}) => rpc('browser.network.get', { tabID, params: { requestID } }),
    },
    snapshot: ({ tabID, maxElements, maxTextBytes } = {}) =>
      rpc('browser.snapshot', { tabID, params: { maxElements, maxTextBytes } }),
    find: ({ tabID, text } = {}) => rpc('browser.find', { tabID, params: { text } }),
    click: ({ tabID, ref, generation } = {}) =>
      rpc('browser.click', { tabID, params: { ref, generation } }),
    fill: ({ tabID, ref, value, generation } = {}) =>
      rpc('browser.fill', { tabID, params: { ref, value, generation } }),
    fill_form: ({ tabID, fields, generation } = {}) =>
      rpc('browser.fill_form', { tabID, params: { fields, generation } }),
    select: ({ tabID, ref, values, by = 'value', generation } = {}) =>
      rpc('browser.select', { tabID, params: { ref, values, by, generation } }),
    check: ({ tabID, ref, checked = true, generation } = {}) =>
      rpc('browser.check', { tabID, params: { ref, checked, generation } }),
    press: ({ tabID, key } = {}) => rpc('browser.press', { tabID, params: { key } }),
    scroll: ({ tabID, deltaY = 500 } = {}) => rpc('browser.scroll', { tabID, params: { deltaY } }),
    wait: ({ tabID, condition = 'load', text, selector, timeoutMs = 15_000 } = {}) =>
      rpc('browser.wait', { tabID, params: { condition, text, selector, timeoutMs }, timeoutMs: timeoutMs + 2000 }),
    evaluate: async ({ tabID, script } = {}) => {
      const res = await rpc('browser.evaluate', { tabID, params: { script } });
      return res && typeof res === 'object' && 'value' in res ? res.value : res;
    },
    page_state: ({ tabID } = {}) => rpc('browser.page_state', { tabID }),
    extract_cards: ({ tabID, limit = 12 } = {}) => rpc('browser.extract_cards', { tabID, params: { limit } }),
    search_jobs: ({ tabID, query, location } = {}) => rpc('browser.search_jobs', { tabID, params: { query, location } }),
    apply_filter: ({ tabID, label } = {}) => rpc('browser.apply_filter', { tabID, params: { label } }),
    screenshot: ({ tabID, fullPage = false } = {}) =>
      rpc('browser.screenshot', { tabID, params: { fullPage } }),
    get_info: ({ tabID } = {}) => rpc('browser.get_info', { tabID }),
    get_url: ({ tabID } = {}) => rpc('browser.get_url', { tabID }),
    files: {
      upload: ({ tabID, ref, path, paths, approved = false } = {}) =>
        rpc('files.upload', { tabID, params: { ref, path: path ?? paths?.[0], approved } }),
    },
  };
}
