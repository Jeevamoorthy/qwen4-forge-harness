# Navigation Patterns

```js
const tabs = await tools.browser.tabs.list();
const tab = tabs.find(t => t.url.includes("indeed.com"))
  ?? await tools.browser.tabs.open({ url: "https://in.indeed.com/" });
const tabID = tab.id;
await tools.browser.wait({ tabID, condition: "load", timeoutMs: 15000 });
return await tools.browser.get_info({ tabID });
```

- Reuse existing tabs; never call `navigate` repeatedly on a loading tab.
- `tabs.open` and `tabs.close` wait for authoritative desktop state acknowledgment.
