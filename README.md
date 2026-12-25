<div align="center">

<img src="assets/logo.svg" alt="Qwen4 Forge Logo" width="112" height="112" />

# Qwen4 Forge Harness

**Local-First AI Coding & Browser Agent Harness · Rust · Axum · Tauri 2 · React · Playwright CDP**

[![Rust](https://img.shields.io/badge/Core-Rust%20%2B%20Axum%200.8-22d3ee?style=for-the-badge)](Cargo.toml)
[![Desktop](https://img.shields.io/badge/Desktop-Tauri%202%20%2B%20React%2018-818cf8?style=for-the-badge)](desktop/)
[![Browser](https://img.shields.io/badge/Browser-Plugin%20v4%20%2B%20CDP-a855f7?style=for-the-badge)](src/browser_plugin/)
[![Inference](https://img.shields.io/badge/Inference-llama.cpp%20CUDA%2012.4-34d399?style=for-the-badge)](#deep-dive-mtp--moe-hybrid-cache)

<br />

<img src="assets/banner.svg" alt="Qwen4 Forge Banner" width="100%" />

</div>

---

## Workspace Preview

<div align="center">
  <img src="assets/harness_ui_showcase.svg" alt="Qwen4 Forge 3-Pane Desktop Agent Harness Showcase" width="100%" />
</div>

> **Qwen4 Forge Harness** is the complete source repository for the local-first AI agent workspace — combining a high-throughput Rust backend (`qwen4-pane`, `qwen4-osd`), a Tauri 2 + React desktop workbench, SQLite turn snapshots with per-file revert/undo, a permission-gated Browser Plugin v4 bridge, and a `llama.cpp` CUDA supervisor tuned to run **Qwen4-35B-A3B** at **~60 tok/s on 8 GB VRAM**.
>
> *Note: Large `.gguf` model weights, compiled native executables (`.exe`/`.dll`), runtime logs, and personal profile data are intentionally excluded from this repository.*

---

## Table of Contents

- [Key Capabilities](#key-capabilities)
- [System Architecture](#system-architecture)
- [Intelligence & Context Stack](#intelligence--context-stack)
- [Browser Plugin v4 & Safety Model](#browser-plugin-v4--safety-model)
- [Repository Structure](#repository-structure)
- [Deep Dive: MTP & MoE Hybrid Cache](#deep-dive-mtp--moe-hybrid-cache)
- [Benchmark Progression](#benchmark-progression)
- [Multi-Model Configuration](#multi-model-configuration)
- [Quick Start & Build](#quick-start--build)
- [Verification & Tests](#verification--tests)
- [Security & Privacy](#security--privacy)

---

## Key Capabilities

| Area | Feature | Implementation |
| :--- | :--- | :--- |
| **Agent Engine** | Multi-turn tool-calling agent loop with thinking timeline & approval gates | `src/agent.rs`, `src/thinking.rs`, `src/writing_guard.rs` |
| **Local Proxy & Supervisor** | Axum HTTP/SSE proxy with auto-compaction, prefix caching & `llama.cpp` lifecycle | `src/proxy.rs`, `run_qwen4_supervisor.ps1` |
| **QEE v1 Guardrails** | Multiplexes MCP tools, caches graph lookups, blocks repeated edit→fail loops | `src/qee.rs`, `src/tools.rs`, `mcp_servers.json` |
| **Snapshots & Undo** | SQLite-backed workspace edits with per-file revert and full undo-turn controls | `src/snapshots.rs`, `src/desktop_api.rs` |
| **Browser Plugin v4** | Single-owner WebView2 / Playwright CDP bridge with `@eN` refs & permission tiers | `src/browser_plugin/`, `src/browser_hub.rs`, `desktop/browser/` |
| **Desktop Workbench** | 3-pane React + CodeMirror 6 + Three.js GLB viewer + Command Palette (`Ctrl+K`) | `desktop/src/`, `desktop/src-tauri/` |
| **Portable Launcher** | Lightweight Rust desktop launcher wrapping the backend & browser shell | `launcher/` |
| **Resume & Jobs Studio** | Local SQLite job tracker & structured resume studio (template defaults included) | `src/jobs_db.rs`, `src/resume.rs`, `desktop/src/components/` |
| **OSD Companion** | Optional floating overlay binary (`qwen4-osd`) for local interview/prompt assistance | `src/bin/qwen4-osd.rs` |

---

## System Architecture

<div align="center">
  <img src="assets/architecture.svg" alt="Qwen4 Forge System Architecture" width="100%" />
</div>

The harness is organized into four clean layers:

1. **Desktop UI Layer (`desktop/`)** — A React 18 + Vite + Tailwind + TypeScript workspace bundled inside Tauri 2 (WebView2). Includes:
   - `LeftRail.tsx` — Conversations, workspace navigation, and quick actions
   - `ThinkingTimeline.tsx` — Structured reasoning & tool-call timeline
   - `CodeViewer.tsx` — CodeMirror 6 editor with draft preservation & disk-conflict checks (`Ctrl+S`)
   - `BrowserPane.tsx` & `BrowserToolbar.tsx` — Live embedded browser controls & manual sign-in
   - `ModelPreview.tsx` — Interactive Three.js `.glb` 3D previewer (includes `assets/Fox.glb`)
   - `ArtifactPreview.tsx` & `WebPreview.tsx` — Live HTML/source previews
   - `CommandPalette.tsx` — `Ctrl+K` fuzzy switcher for chats, files, and actions
   - `SummaryPanel.tsx` — Workspace diffs, sources, and revert/undo controls
   - `SettingsModal.tsx` — Local model, tool, and server configuration
   - `JobsTrackerPane.tsx` & `ResumeStudioPane.tsx` — Optional local career tooling
2. **Rust Core Harness (`src/`)** — Dual-binary Cargo package (`qwen4-pane` default + `qwen4-osd`):
   - `proxy` mode — Serves the Axum API, SSE streaming, QEE MCP multiplexer, and browser plugin RPC
   - `mcp` mode — Exposes native terminal & filesystem tools over stdio MCP
   - `cli` mode — Terminal chat & scripting interface
   - `pdf-read` mode — Extracts text from local PDFs via `pdf-extract`
3. **Browser & MCP Tooling (`desktop/browser/`, `skills/browser/`)** — Playwright Core DOM snapshot/action engine with generation-aware `@eN` element references, diagnostic console/network hooks, and a structured browser playbook skill.
4. **Local Inference Engine (`llama.cpp` CUDA)** — Supervised via `run_qwen4_supervisor.ps1` with multi-model profiles in `models.ini` and verified shard metadata in `manifest.json`.

---

## Intelligence & Context Stack

<div align="center">
  <img src="assets/intelligence_stack.svg" alt="Qwen4 Forge Intelligence and Context Stack" width="100%" />
</div>

| Layer | Component | Role |
| :--- | :--- | :--- |
| **Architecture Memory** | **Graphify** (`graphify-mcp`) | Whole-project dependency graph, subsystem communities, and impact paths cached in `qee_tool_cache` |
| **Live Code Intelligence** | **Serena** (`serena`) | Symbol-level navigation and refactoring (`find_symbol`, `find_referencing_symbols`, `replace_symbol_body`) |
| **Context Optimization** | **Context-Mode + Auto-Compactor** | `context-mode` sandboxed execution, `>4,500` char read hints (`[QEE_HINT]`), `75%` auto-compaction & `tool_<sha256>.txt` spill |
| **Execution Guardrails** | **QEE v1** (`src/qee.rs`) | Multiplexes MCP servers over `/mcp`, tracks `qee_failure_memory`, prevents redundant failing retries |

---

## Browser Plugin v4 & Safety Model

<div align="center">
  <img src="assets/browser_plugin_flow.svg" alt="Browser Plugin Protocol v4 and Permission Tiers" width="100%" />
</div>

The browser automation layer is built around strict ownership, freshness, and safety guarantees:

- **Versioned single-owner attachment (`PROTOCOL_VERSION = 4`)**: `/plugin/attach` rejects incompatible clients (`VERSION_MISMATCH`) and retires superseded connections (`REPLACED`).
- **Stale-state rejection**: Older state sequence numbers are rejected (`STALE_STATE`); duplicates are idempotent.
- **Fail-fast detach**: Disconnecting fails pending in-flight commands immediately (`DETACHED`) with zero blind retries.
- **Generation-aware `@eN` references**: Every DOM snapshot increments a generation ID; stale refs fail with `STALE_REF` instead of clicking the wrong element.
- **Three permission tiers (`src/browser_plugin/permissions.rs`)**:
  - **Allow**: Read-only inspection (`browser.snapshot`, tab listing, waits)
  - **Confirm**: Side-effecting navigation and interaction (click, fill, open URL)
  - **Deny by default**: `browser.evaluate` (`PERMISSION_DENIED`) and `files.upload` (`UPLOAD_DENIED`) require explicit approval.
- **Privacy masking**: Password fields and sensitive input values are stripped from agent snapshots.

See [`skills/browser/SKILL.md`](skills/browser/SKILL.md) and its references (`navigation.md`, `forms.md`, `diagnostics.md`, `recovery.md`) for the operational agent playbook.

---

## Repository Structure

```text
qwen4-forge-harness/
├── Cargo.toml                  # Rust workspace manifest (qwen4-pane + qwen4-osd)
├── WORKBENCH.md                # Workbench usage & verification guide
├── manifest.json               # Engine & model shard SHA-256 manifest
├── models.ini                  # Portable multi-model llama.cpp config template
├── mcp_servers.json            # Portable MCP server definitions
├── index.html                  # Standalone web entry page
├── launch_qwen4_app.ps1        # App launcher script
├── launch_qwen4_workspace.ps1  # Full workspace bootstrap script
├── run_qwen4_supervisor.ps1    # llama.cpp CUDA supervisor & tuning script
├── run_fara9b.ps1              # Quick launcher for dust-research-v1-9b
├── run_occ4b.ps1               # Quick launcher for OCC-4B-Q4_K_M
├── stop_qwen4.ps1              # Graceful shutdown script
├── src/
│   ├── main.rs                 # CLI entrypoint: proxy | mcp | cli | pdf-read
│   ├── agent.rs                # Agent loop & tool orchestration
│   ├── proxy.rs                # Axum HTTP/SSE proxy & context compaction
│   ├── desktop_api.rs          # REST/SSE API for the desktop workbench
│   ├── qee.rs                  # QEE v1 guardrails, caching & MCP routing
│   ├── tools.rs                # Native terminal, file, and PDF tools
│   ├── snapshots.rs            # SQLite edit snapshots & undo/revert engine
│   ├── thinking.rs             # Structured reasoning trace parser
│   ├── writing_guard.rs        # Output quality & safety guardrails
│   ├── browser_hub.rs          # Local browser session coordinator
│   ├── browser_plugin/         # Protocol v4 registry, permissions, ops & RPC
│   ├── jobs_db.rs              # Optional SQLite jobs tracker backend
│   ├── resume.rs               # Optional Resume Studio profile engine (template)
│   ├── cli.rs                  # Terminal agent runner
│   ├── addon.html              # Embedded helper UI
│   └── bin/qwen4-osd.rs        # Optional floating OSD companion binary
├── desktop/
│   ├── package.json            # React 18, Vite 6, CodeMirror 6, Three.js, Playwright
│   ├── src/                    # Frontend components, hooks & API client
│   ├── src-tauri/              # Tauri 2 native desktop wrapper
│   └── browser/                # Playwright DOM snapshot/action engine & tests
├── launcher/                   # Standalone Rust desktop launcher crate
├── skills/
│   └── browser/                # Browser automation SKILL.md + references
└── assets/                     # SVGs, showcase visuals, icons & Fox.glb sample
```

---

## Deep Dive: MTP & MoE Hybrid Cache

<div align="center">
  <img src="assets/moe_hybrid_pipeline.svg" alt="MTP and MoE Hybrid Cache Pipeline" width="100%" />
</div>

Running a **30.88 GB** 35B MoE model (`40` layers) on an **8 GB VRAM** laptop GPU (RTX 4060 Laptop + Ryzen 7 7435HS + 24 GB DDR5) reaches **59.58–61.47 tok/s** by coordinating four optimizations:

1. **MTP Speculative Decoding** (`--spec-type draft-mtp --spec-draft-n-max 10 --spec-draft-p-min 0.1`) — Predicts up to 10 candidate tokens per burst and verifies in parallel (~70–85% acceptance on deterministic code).
2. **MoE GPU Cache + CPU-Share** (`--n-cpu-moe 36 --moe-cache-mib 1408 --moe-cache-cpu-share 0.8`) — Evaluates 80% of expert cache misses directly on CPU DDR5/L3 instead of stalling the GPU over PCIe 4.0 x8, jumping throughput from `30.99` to `61.47 tok/s`.
3. **Physical-Core Decode Affinity** (`-t 8 -tb 16`) — Locks memory-bandwidth-bound decode to 8 physical cores while using all 16 threads for compute-bound prompt eval.
4. **In-VRAM `q4_0` KV Cache + `-lm none`** — Keeps the full 64K KV cache in VRAM (`-fa on`, `-ub 512`) and avoids NVMe mmap thrashing (`9.32 tok/s` → `59.58 tok/s`).

---

## Benchmark Progression

<div align="center">
  <img src="assets/benchmark_chart.svg" alt="Qwen4-35B-A3B Benchmark Progression Chart" width="100%" />
</div>

| Configuration | Context (`-c`) | Steady Decode | Prompt Eval | VRAM Used / Free | Speedup |
| :--- | :---: | :---: | :---: | :---: | :---: |
| Naive `-lm mmap` baseline | `16,384` | `9.32 tok/s` | `5.35 tok/s` | `7,146 / 811 MiB` | `0.35×` |
| Original baseline (`cpu-share = 0.0`) | `65,536` | `26.29 tok/s` | `~40 tok/s` | `7,353 / 604 MiB` | `1.00×` |
| **Optimized 64K (Default)** | **`65,536`** | **`59.58 tok/s`** | **`51.30 tok/s`** | **`7,658 / 299 MiB`** | **`2.27×`** |
| **Optimized 16K (Peak)** | **`16,384`** | **`61.47 tok/s`** | **`50.88 tok/s`** | **`7,619 / 338 MiB`** | **`2.34×`** |

---

## Multi-Model Configuration

Edit [`models.ini`](models.ini) to point to your local `.gguf` weights (downloaded separately):

- **Qwen4-35B-A3B-UD-Q3_K_XL** (default startup profile, vision projector optional)
- **Qwen4-35B-A3B-UD-Q4_K_XL** (higher quality quantization)
- **dust-research-v1-9b-Q8_0** (lightweight 9B research/vision model via `run_fara9b.ps1`)
- **OCC-4B-Q4_K_M** (compact 4B local model via `run_occ4b.ps1`)

<div align="center">
  <img src="assets/occ4b_preview.png" alt="OCC-4B Companion Icon" width="72" height="72" />
</div>

---

## Quick Start & Build

### Prerequisites
- **Rust** (stable toolchain, 2021 edition)
- **Node.js** 18+ & npm
- **Microsoft Edge or Google Chrome** (for Playwright Core browser pane)
- **Optional:** `llama.cpp` CUDA binary (`bin/llama-b13097/`) & `.gguf` weights placed in the repo root

### Build Backend, Frontend & Launcher

```powershell
# 1. Build Rust core harness (qwen4-pane + qwen4-osd)
cargo build --release

# 2. Install & build desktop React UI
npm install --prefix desktop
npm run build --prefix desktop

# 3. Build lightweight launcher executable
cargo build --release --manifest-path launcher/Cargo.toml
```

### Run Backend Modes

```powershell
# Start Axum proxy + desktop API + browser plugin RPC
.\target\release\qwen4-pane.exe proxy

# Start stdio MCP tool server
.\target\release\qwen4-pane.exe mcp

# Run interactive CLI mode
.\target\release\qwen4-pane.exe cli

# Extract text from a PDF
.\target\release\qwen4-pane.exe pdf-read path\to\file.pdf
```

See [`WORKBENCH.md`](WORKBENCH.md) for workbench shortcuts, browser setup, and safety notes.

---

## Verification & Tests

```powershell
# Rust unit & async browser-plugin tests
cargo test

# Desktop TypeScript type-check & production Vite build
npm run build --prefix desktop

# Playwright browser bridge & unit tests
node desktop/browser/bridge.test.mjs
node desktop/browser/pane.test.mjs
node desktop/browser/tests/actions.test.mjs
node desktop/browser/tests/execute.test.mjs
node desktop/browser/tests/refs.test.mjs
node desktop/browser/tests/snapshot.test.mjs
```

---

## Security & Privacy

- All local services (proxy, WebView2/Playwright CDP bridge) bind strictly to **loopback (`127.0.0.1`)**.
- Browser plugin RPC endpoints require `X-Forge-Browser-Token`.
- Password fields and input values are excluded from agent DOM snapshots.
- Default profile templates in `src/resume.rs`, `src/jobs_db.rs`, and `src/bin/qwen4-osd.rs` use placeholder values — configure your own details locally in `Qwen4_Workspace/`.
- Sample 3D model credit: see [`assets/Fox-credits.txt`](assets/Fox-credits.txt).
