# Diagnostics Patterns

- `await tools.browser.console({ tabID })` — bounded console logs/errors.
- `await tools.browser.frames({ tabID })` — main and child frame metadata.
- `await tools.browser.network.list({ tabID })` — request metadata (cookies & auth headers excluded).
- `await tools.browser.network.get({ tabID, requestID })` — single request metadata lookup.
- `await tools.browser.screenshot({ tabID })` — bounded viewport preview image.
