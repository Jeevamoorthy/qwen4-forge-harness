# Form Filling Patterns

```js
const snap = await tools.browser.snapshot({ tabID });
const email = await tools.browser.find({ tabID, text: "Email" });
if (!email.found) return { ok: false, reason: "Email field missing" };
const filled = await tools.browser.fill_form({
  tabID,
  generation: snap.generation,
  fields: [{ ref: email.ref, value: "user@example.com" }],
});
return { filled, verify: await tools.browser.snapshot({ tabID }) };
```

- Separate filling from submitting: verify every value in a fresh snapshot before submitting.
- Never submit forms or upload files without explicit user approval.
