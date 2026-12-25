# Recovery Patterns

1. **`STALE_REF`:** Call `tools.browser.snapshot({ tabID })` to get a new generation and fresh `@eN` refs.
2. **`DETACHED` / `REPLACED`:** Stop immediately. Do NOT retry mutating clicks or form submissions.
3. **`TIMEOUT`:** Check `get_info` / `snapshot` first to see whether the action already succeeded before retrying.
4. **CAPTCHA / login wall:** Pause and ask the user to complete it manually in the native WebView2 tab.
