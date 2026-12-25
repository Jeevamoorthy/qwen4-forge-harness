# Qwen4 Forge Workbench

Launch `Qwen4 Forge Embedded.exe` from this folder. Keep the folder structure intact. This launcher uses the `qwen4-pane` backend on port 18082.

Close older Forge windows before launching this build. If port 8080 belongs to another application, the launcher will refuse to replace it. Model selection and GPU requirements remain controlled by Forge's model settings.

## Using the workbench

- Press **Ctrl+K** to search conversations, workspace files and actions.
- Open the summary panel to inspect workspace changes and sources.
- Use the message actions to edit, reload or delete a message. Stop an active turn before changing its history or workspace.
- The activity panel shows progress and the latest available engine state. A waiting turn may be awaiting a model, tool or approval. Stop cancels pending approvals.
- Workspace edits have per-file revert and undo-turn controls. Review the changes before reverting.
- Preview HTML, source files and supported GLB models in the right pane.
- Edit text files in the source viewer and save with **Ctrl+S** or **Save**. Forge preserves drafts while switching tabs and rejects saves if the file changed on disk.

## Real websites

The browser tools use Node.js, Playwright Core and an installed Edge or Chrome. The browser pane renders a headless browser session inside Forge. Sign in manually using the pane's field entry controls. The agent can read visible page text and request a click. Opening sites and clicking elements require confirmation. Password fields and input values are excluded from agent page snapshots.

The dedicated profile retains browser sessions locally under `Qwen4_Workspace/embedded_browser_profile`. Its debugging endpoint listens on loopback while running, so only use it on a trusted computer. Site policies and authentication challenges can still limit automation. Use the external link button if a site requires a visible browser.

For a plain request to open a URL, Forge opens the dedicated browser. For a site inside an HTML preview, use the browser button if embedding is blocked.

## Verification

From the workspace root, run `cargo test --offline`, `npm run build --prefix desktop` and `node desktop/browser/bridge.test.mjs`. The browser test uses a temporary profile and a local test site. Building the launcher requires `cargo build --release --offline --manifest-path launcher/Cargo.toml`.

Forge remains a local-model application. Its available tools, model quality and installed integrations determine what an agent can accomplish. Some Codex cloud and hosted-service features require separate infrastructure.
