//! Sandboxed workspace tools, MCP dispatch and the Git plugin manager.
use serde_json::{json, Value};
use std::{path::{Component, Path, PathBuf}, process::Stdio, time::Duration, sync::OnceLock};
use tokio::{io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader}, process::Command};

pub type Res<T> = Result<T, String>;
const READ_CHUNK: usize = 5800; // stays under the proxy's 6000-char spill limit
const SECRETS: [&str; 6] = ["API_KEY", "TOKEN", "SECRET", "PASSWORD", "CREDENTIAL", "AUTH"];

fn err(e: impl std::fmt::Display) -> String { e.to_string() }

pub fn pdf_text(bytes: &[u8]) -> Res<String> {
    if bytes.len() > 20_000_000 || !bytes.starts_with(b"%PDF-") {
        return Err("Expected a PDF file of at most 20 MB.".into());
    }
    let text = std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(bytes))
        .map_err(|_| "PDF parsing failed. The file may be damaged or unsupported.".to_string())?
        .map_err(|e| format!("PDF extraction failed: {e}"))?;
    if text.trim().is_empty() {
        return Err("No selectable text found. This PDF may be scanned and require OCR.".into());
    }
    Ok(text)
}

#[cfg(test)]
mod pdf_tests {
    use super::pdf_text;

    #[test]
    fn extracts_selectable_pdf_text_and_rejects_invalid_input() {
        let stream = "BT /F1 12 Tf 72 720 Td (Resume skills: Rust) Tj ET";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_string(),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
            format!("<< /Length {} >>\nstream\n{}\nendstream", stream.len(), stream),
        ];
        let mut pdf = "%PDF-1.4\n".to_string();
        let mut offsets = vec![0];
        for (i, obj) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.push_str(&format!("{} 0 obj\n{}\nendobj\n", i + 1, obj));
        }
        let xref = pdf.len();
        pdf.push_str("xref\n0 6\n0000000000 65535 f \n");
        for off in &offsets[1..] { pdf.push_str(&format!("{off:010} 00000 n \n")); }
        pdf.push_str(&format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"));
        assert!(pdf_text(pdf.as_bytes()).unwrap().contains("Resume skills: Rust"));
        assert!(pdf_text(b"not a PDF").is_err());
    }
}

pub fn ws() -> PathBuf {
    let root = std::env::var_os("QWEN4_ROOT").map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().expect("cwd"));
    std::path::absolute(root.join("Qwen4_Workspace")).expect("workspace path")
}

pub fn active_folder() -> PathBuf {
    let cfg = std::fs::read_to_string(ws().join("workspace_config.json")).ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok());
    match cfg.as_ref().and_then(|c| c["active_folder"].as_str()).map(PathBuf::from) {
        Some(p) if p.is_dir() => p,
        _ => ws().join("workspace"),
    }
}

pub fn set_folder(path: &str) -> Res<String> {
    let p = std::path::absolute(path.trim()).map_err(err)?;
    if !p.is_dir() { return Err(format!("Directory does not exist: {}", p.display())); }
    let p = p.to_string_lossy().into_owned();
    std::fs::write(ws().join("workspace_config.json"), json!({"active_folder": p}).to_string()).map_err(err)?;
    Ok(p)
}

/// Resolve `rel` inside `root`, following symlinks so they cannot be used to escape.
pub(crate) fn safe_path(root: &Path, rel: &str) -> Res<PathBuf> {
    let denied = || format!("Access denied: path escapes active folder ({rel})");
    let root = root.canonicalize().map_err(err)?;
    let full = root.join(rel);
    let mut base = full.as_path();
    while base.symlink_metadata().is_err() { base = base.parent().ok_or_else(denied)?; }
    let rest = full.strip_prefix(base).map_err(err)?;
    if rest.components().any(|c| !matches!(c, Component::Normal(_))) { return Err(denied()); }
    let mut out = base.canonicalize().map_err(err)?;
    if !out.starts_with(&root) { return Err(denied()); }
    if !rest.as_os_str().is_empty() { out.push(rest); }
    Ok(out)
}

pub const FOX_GLB: &[u8] = include_bytes!("../assets/Fox.glb");
pub const FOX_CREDITS: &str = include_str!("../assets/Fox-credits.txt");

pub fn tool_list() -> Value {
    let t = |name: &str, desc: &str, props: Value, req: &[&str]| json!({"name": name, "description": desc,
        "inputSchema": {"type": "object", "properties": props, "required": req}});
    let s = json!({"type": "string"});
    let b = json!({"type": "boolean"});
    json!([
        t("list_files", "Read-only: list files inside the workspace directory.", json!({"subdir": s}), &[]),
        t("read_file", "Read-only: read a text file or extract selectable text from a PDF in the workspace (or a spilled tool output). Long files are paged; pass offset to continue.",
          json!({"path": s, "offset": {"type": "integer"}}), &["path"]),
        t("git_status", "Read-only: show git status/diff/log in the workspace.",
          json!({"mode": {"type": "string", "enum": ["status", "diff", "log"]}}), &[]),
        t("execute", "Run isolated JavaScript code mode with tools.browser.* (tabs.open/list/focus/close, snapshot with @eN refs, find, click, fill, fill_form, select, check, press, scroll, wait, evaluate, screenshot, get_info, get_url, files.upload) to chain multiple browser operations in one call. Never use setTimeout; use tools.browser.wait({ tabID, condition, timeoutMs }).",
          json!({"code": s, "timeout_ms": {"type": "integer"}}), &["code"]),
        t("browser_open", "Open a real website in the dedicated Forge browser pane. The user signs in manually. Requires confirmation.",
          json!({"url": s}), &["url"]),
        t("browser_read", "Read visible text, form field metadata, and interactive element references from the current Forge browser page. Never reads password values.",
          json!({}), &[]),
        t("browser_click", "Click an element reference returned by browser_read. Requires confirmation.",
          json!({"ref": s}), &["ref"]),
        t("browser_type", "Type or fill text into an input or textarea reference returned by browser_read. Set clear=true to replace existing text.",
          json!({"ref": s, "text": s, "clear": b}), &["ref", "text"]),
        t("browser_select", "Select an option by value or visible label in a <select> dropdown reference returned by browser_read.",
          json!({"ref": s, "value": s}), &["ref", "value"]),
        t("browser_key", "Press a keyboard key in the current browser page (Enter, Tab, Shift+Tab, Escape, Backspace, Delete, ArrowUp, ArrowDown, ArrowLeft, ArrowRight, Control+A).",
          json!({"key": s}), &["key"]),
        t("browser_scroll", "Scroll the current browser page vertically by delta pixels (positive = down, negative = up).",
          json!({"delta": {"type": "integer"}}), &["delta"]),
        t("browser_screenshot", "Capture a visual screenshot of the current browser page so you can inspect its layout, buttons, forms, and visual state directly.",
          json!({}), &[]),
        t("search_files", "Read-only: search for a text or regex pattern across files inside the workspace (skips node_modules, target, .git).",
          json!({"pattern": s, "subdir": s}), &["pattern"]),
        t("edit_file", "Confirmation-required: replace an exact text snippet inside an existing workspace file. Prefer this over write_file for targeted changes.",
          json!({"path": s, "target": s, "replacement": s, "approved": b}), &["path", "target", "replacement"]),
        t("import_animal", "Import a real, rigged animal mesh into the workspace. Currently supports fox. This is a licensed reusable asset, not a custom reconstruction. Creates a GLB and attribution file without overwriting existing files.",
          json!({"species": {"type": "string", "enum": ["fox"]}, "path": s}), &["species", "path"]),
        t("write_file", "Confirmation-required: write a file inside the workspace.", json!({"path": s, "content": s, "approved": b}), &["path", "content"]),
        t("run_command", "Confirmation-required: run a PowerShell command inside the workspace (no inherited secrets).", json!({"command": s, "approved": b}), &["command"]),
        t("install_plugin", "Confirmation-required: one-step GitHub plugin installer (clone, Python deps or Windows release binary).",
          json!({"url": s, "install_deps": b, "approved": b}), &["url"]),
    ])
}

async fn capped(mut r: impl AsyncRead + Unpin, max: usize) -> Vec<u8> {
    let (mut out, mut buf) = (Vec::with_capacity(max.min(1 << 16)), [0u8; 4096]);
    while let Ok(n @ 1..) = r.read(&mut buf).await {
        // once `out` is full, `max - out.len()` would underflow (panic in debug, wrap to usize::MAX
        // in release, defeating the cap entirely); saturating_sub keeps `room` at 0 and we still
        // drain the pipe below so the child process never blocks on a full stdout/stderr buffer.
        let room = max.saturating_sub(out.len());
        out.extend_from_slice(&buf[..n.min(room)]);
    }
    out
}

/// Run with a timeout, bounded output and no inherited secrets.
pub async fn run(prog: &str, args: &[&str], cwd: &Path, secs: u64) -> Res<(i32, String)> {
    let mut cmd = Command::new(prog);
    cmd.args(args).current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    for (k, _) in std::env::vars_os() {
        if SECRETS.iter().any(|s| k.to_string_lossy().to_uppercase().contains(s)) { cmd.env_remove(k); }
    }
    let mut child = cmd.spawn().map_err(|e| format!("{prog}: {e}"))?;
    let pid = child.id();
    let (o, e) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let done = tokio::time::timeout(Duration::from_secs(secs), async { tokio::join!(child.wait(), capped(o, 20_000), capped(e, 8_000)) }).await;
    match done {
        Ok((status, o, e)) => Ok((status.map_err(err)?.code().unwrap_or(-1),
            format!("{}{}", String::from_utf8_lossy(&o), String::from_utf8_lossy(&e)))),
        Err(_) => {
            if let (true, Some(pid)) = (cfg!(windows), pid) {
                let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]).output().await;
            }
            Err(format!("{prog} timed out after {secs}s"))
        }
    }
}

struct BrowserWorker {
    _child: tokio::process::Child,
    input: tokio::process::ChildStdin,
    output: BufReader<tokio::process::ChildStdout>,
}

// Keep the browser bridge connected between input events.
pub async fn browser_pane(input: Value, frame: bool) -> Res<Value> {
    static WORKER: OnceLock<tokio::sync::Mutex<Option<BrowserWorker>>> = OnceLock::new();
    let mut worker = WORKER.get_or_init(|| tokio::sync::Mutex::new(None)).lock().await;
    let root = ws();
    let script = root.parent().ok_or("Forge root unavailable")?.join("desktop/browser/pane.mjs");
    let profile = root.join("embedded_browser_profile");
    if worker.is_none() {
        let mut cmd = Command::new("node");
        cmd.arg(script).arg(&profile).arg("--serve").current_dir(&root).stdin(Stdio::piped())
            .stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
        for (k, _) in std::env::vars_os() {
            if SECRETS.iter().any(|s| k.to_string_lossy().to_uppercase().contains(s)) { cmd.env_remove(k); }
        }
        let mut child = cmd.spawn().map_err(err)?;
        let input = child.stdin.take().ok_or("Browser input unavailable")?;
        let output = BufReader::new(child.stdout.take().ok_or("Browser output unavailable")?);
        *worker = Some(BrowserWorker { _child: child, input, output });
    }
    let w = worker.as_mut().unwrap();
    let payload = format!("{}\n", input);
    let exchange = async {
        w.input.write_all(payload.as_bytes()).await.map_err(err)?;
        let mut line = String::new();
        if w.output.read_line(&mut line).await.map_err(err)? == 0 {
            return Err("Browser bridge stopped".to_string());
        }
        serde_json::from_str::<Value>(&line).map_err(err)
    };
    let response = match tokio::time::timeout(Duration::from_secs(55), exchange).await {
        Ok(Ok(v)) => v,
        _ => { *worker = None; return Err("Browser bridge stopped or timed out. Reopen the page.".into()); }
    };
    if response["ok"] != true {
        return Err(response["error"].as_str().unwrap_or("Browser action failed").into());
    }
    let mut result = response["result"].clone();
    if frame && result["closed"] != true && result["image"].as_str().is_none_or(str::is_empty) {
        use base64::Engine;
        let bytes = std::fs::read(profile.join("forge-frame.jpg")).map_err(err)?;
        result["image"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
    }
    Ok(result)
}

pub async fn call_tool(name: &str, args: &Value) -> Res<String> {
    let arg = |k: &str| args[k].as_str().ok_or_else(|| format!("missing argument: {k}"));
    let root = active_folder();
    if matches!(name, "write_file" | "edit_file" | "run_command" | "install_plugin" | "import_animal" | "browser_open" | "browser_click" | "browser_type" | "browser_select" | "browser_key") && args["approved"] != true {
        return Err(format!("DENIED: {name} requires user confirmation (approved=true)."));
    }
    match name {
        "execute" => {
            let code = arg("code")?;
            let timeout_ms = args["timeout_ms"].as_u64().unwrap_or(15_000).clamp(200, 30_000);
            run_execute_js(code, timeout_ms).await
        }
        "browser_open" | "browser_read" | "browser_click" | "browser_type" | "browser_select" | "browser_key" | "browser_scroll" | "browser_screenshot" => {
            // Prefer the live native WebView2 host when connected (zero headless/Playwright).
            if let Some(hub) = crate::browser_hub::global_hub() {
                if hub.is_host_connected().await {
                    let resp = match name {
                        "browser_open" => {
                            hub.call(json!({
                                "method": "tabs.open",
                                "params": { "url": arg("url")?, "reuse": true },
                                "timeout_ms": 20000
                            })).await
                        }
                        _ => {
                            let list = hub.call(json!({ "method": "tabs.list", "params": {}, "timeout_ms": 5000 })).await;
                            let tab_id = list["result"].as_array()
                                .and_then(|arr| arr.iter().find(|t| t["active"] == true).or_else(|| arr.last()))
                                .and_then(|t| t["id"].as_str())
                                .unwrap_or("")
                                .to_string();
                            if tab_id.is_empty() {
                                json!({ "ok": false, "error": { "code": "TAB_NOT_FOUND", "message": "No open native browser tab. Call browser_open first." } })
                            } else {
                                match name {
                                    "browser_read" => hub.call(json!({ "tab_id": tab_id, "method": "browser.snapshot", "params": {}, "timeout_ms": 15000 })).await,
                                    "browser_click" => hub.call(json!({ "tab_id": tab_id, "method": "browser.click", "params": { "ref": arg("ref")? }, "timeout_ms": 15000 })).await,
                                    "browser_type" => hub.call(json!({ "tab_id": tab_id, "method": "browser.fill", "params": { "ref": arg("ref")?, "value": arg("text")? }, "timeout_ms": 15000 })).await,
                                    "browser_select" => hub.call(json!({ "tab_id": tab_id, "method": "browser.select", "params": { "ref": arg("ref")?, "values": [arg("value")?] }, "timeout_ms": 15000 })).await,
                                    "browser_scroll" => hub.call(json!({ "tab_id": tab_id, "method": "browser.scroll", "params": { "deltaY": args["delta"].as_i64().unwrap_or(500).clamp(-3000, 3000) }, "timeout_ms": 10000 })).await,
                                    "browser_key" => hub.call(json!({ "tab_id": tab_id, "method": "browser.press", "params": { "key": arg("key")? }, "timeout_ms": 10000 })).await,
                                    "browser_screenshot" => hub.call(json!({ "tab_id": tab_id, "method": "browser.get_info", "params": {}, "timeout_ms": 10000 })).await,
                                    _ => json!({ "ok": false }),
                                }
                            }
                        }
                    };
                    return Ok(resp.to_string());
                }
            }
            let action = match name {
                "browser_open" => "open",
                "browser_click" => "click",
                "browser_type" => "fill",
                "browser_select" => "select",
                "browser_key" => "key",
                "browser_scroll" => "scroll",
                "browser_screenshot" => "screenshot",
                _ => "read",
            };
            let mut input = json!({"action": action});
            if action == "open" { input["url"] = json!(arg("url")?); input["reuse"] = json!(true); }
            if action == "click" { input["ref"] = json!(arg("ref")?); }
            if action == "fill" {
                input["ref"] = json!(arg("ref")?);
                input["text"] = json!(arg("text")?);
                input["clear"] = json!(args["clear"].as_bool().unwrap_or(true));
            }
            if action == "select" {
                input["ref"] = json!(arg("ref")?);
                input["value"] = json!(arg("value")?);
            }
            if action == "key" { input["key"] = json!(arg("key")?); }
            if action == "scroll" {
                input["delta"] = json!(args["delta"].as_i64().unwrap_or(500).clamp(-3000, 3000));
            }
            if action != "screenshot" {
                input["noFrame"] = json!(true);
            }
            let mut result = browser_pane(input.clone(), action == "screenshot").await?;
            if action != "screenshot" {
                if let Some(m) = result.as_object_mut() { m.remove("image"); }
            }
            if action == "read" && result["status"] == "loading" {
                let url = result["url"].clone();
                for _ in 0..5 {
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    result = browser_pane(input.clone(), false).await?;
                    if result["status"] != "loading" || result["url"] != url { break; }
                }
                if result["status"] == "loading" {
                    result["guidance"] = json!("Still loading after 4 seconds. Do not reopen the same page repeatedly. Try another source or ask the user to check the page.");
                }
            }
            Ok(result.to_string())
        }
        "list_files" => {
            let dir = safe_path(&root, args["subdir"].as_str().unwrap_or("."))?;
            let mut v: Vec<String> = std::fs::read_dir(dir).map_err(err)?.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            v.sort();
            v.truncate(200);
            Ok(if v.is_empty() { "(empty directory)".into() } else { v.join("\n") })
        }
        "read_file" => {
            let rel = arg("path")?;
            let p = safe_path(&root, rel).or_else(|e| safe_path(&ws().join("tool_outputs"), rel).map_err(|_| e))?;
            if p.metadata().map_err(err)?.len() > 20_000_000 { return Err("file larger than 20 MB; use run_command to slice it".into()); }
            let bytes = std::fs::read(&p).map_err(err)?;
            let text = if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) || bytes.starts_with(b"%PDF-") {
                tokio::task::spawn_blocking(move || pdf_text(&bytes)).await.map_err(err)??
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            };
            let off = args["offset"].as_u64().unwrap_or(0) as usize;
            let mut it = text.chars().skip(off);
            let mut out: String = it.by_ref().take(READ_CHUNK).collect();
            if it.next().is_some() { out += &format!("\n[more: call read_file with offset={}]", off + READ_CHUNK); }
            Ok(out)
        }
        "git_status" => {
            let a: &[&str] = match args["mode"].as_str() {
                Some("diff") => &["diff"], Some("log") => &["log", "-n", "10", "--oneline"], _ => &["status", "-s"],
            };
            let (_, out) = run("git", a, &root, 15).await?;
            Ok(if out.trim().is_empty() { "(clean)".into() } else { out.trim().into() })
        }
        "import_animal" => {
            if !arg("species")?.eq_ignore_ascii_case("fox") {
                return Err("Only the bundled fox is available.".into());
            }
            let rel = arg("path")?;
            if !rel.to_ascii_lowercase().ends_with(".glb") { return Err("Use a .glb destination.".into()); }
            let dest = safe_path(&root, rel)?;
            let credit = dest.with_extension("credits.txt");
            if dest.exists() || credit.exists() { return Err("Destination exists; choose a new filename.".into()); }
            if let Some(parent) = dest.parent() { std::fs::create_dir_all(parent).map_err(err)?; }
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&dest).map_err(err)?;
            file.write_all(FOX_GLB).map_err(err)?;
            std::fs::write(credit, FOX_CREDITS).map_err(err)?;
            Ok(format!("Imported fox mesh to {rel} with Survey, Walk and Run animations. Attribution saved alongside it."))
        }
        "search_files" => {
            let pat = arg("pattern")?;
            let re = regex::Regex::new(&format!("(?i){pat}")).or_else(|_| regex::Regex::new(&regex::escape(pat))).map_err(err)?;
            let dir = safe_path(&root, args["subdir"].as_str().unwrap_or("."))?;
            let mut hits = Vec::new();
            let mut stack = vec![dir];
            while let Some(cur) = stack.pop() {
                if hits.len() >= 100 { break; }
                let Ok(rd) = std::fs::read_dir(&cur) else { continue };
                for entry in rd.flatten() {
                    let p = entry.path();
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if matches!(name.as_str(), ".git" | "node_modules" | "target" | "dist" | "embedded_browser_profile") { continue; }
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.metadata().map(|m| m.len() <= 512_000).unwrap_or(false) {
                        if let Ok(text) = std::fs::read_to_string(&p) {
                            let rel = p.strip_prefix(&root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                            for (i, line) in text.lines().enumerate() {
                                if re.is_match(line) {
                                    let clip: String = line.chars().take(160).collect();
                                    hits.push(format!("{rel}:{}: {clip}", i + 1));
                                    if hits.len() >= 100 { break; }
                                }
                            }
                        }
                    }
                }
            }
            Ok(if hits.is_empty() { "No matches found.".into() } else { hits.join("\n") })
        }
        "edit_file" => {
            let (rel, target, replacement) = (arg("path")?, arg("target")?, arg("replacement")?);
            let p = safe_path(&root, rel)?;
            let prev = std::fs::read_to_string(&p).map_err(err)?;
            if !prev.contains(target) {
                return Err(format!("Target text not found in {rel}. Read the file first to match exact text."));
            }
            let count = prev.matches(target).count();
            let next = prev.replacen(target, replacement, 1);
            std::fs::write(&p, &next).map_err(err)?;
            Ok(format!("Edited {rel} (replaced 1 of {count} match(es))."))
        }
        "write_file" => {
            let (rel, content) = (arg("path")?, arg("content")?);
            std::fs::create_dir_all(&root).map_err(err)?;
            let p = safe_path(&root, rel)?;
            if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(err)?; }
            std::fs::write(p, content).map_err(err)?;
            Ok(format!("Wrote {} chars to {rel}", content.chars().count()))
        }
        "run_command" => {
            let (sh, flag): (&str, &[&str]) = if cfg!(windows) { ("powershell", &["-NoProfile", "-Command"]) } else { ("sh", &["-c"]) };
            let mut a = flag.to_vec();
            a.push(arg("command")?);
            let (code, out) = run(sh, &a, &root, 120).await?;
            Ok(format!("exit={code}\n{out}"))
        }
        "install_plugin" => Ok(install_plugin(arg("url")?, args["install_deps"].as_bool().unwrap_or(true)).await?.to_string()),
        _ => Err(format!("Unknown tool: {name}")),
    }
}

// ---------- plugins ----------

pub fn registry() -> Vec<Value> {
    std::fs::read_to_string(ws().join("plugins/plugins.json")).ok()
        .and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_registry(items: &[Value]) -> Res<()> {
    let tmp = ws().join("plugins/plugins.json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(items).map_err(err)?).map_err(err)?;
    std::fs::rename(tmp, ws().join("plugins/plugins.json")).map_err(err)
}

static REGISTRY_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Returns (clean_url, name). The name becomes a directory, so "." and ".." must never pass.
fn parse_repo(url: &str) -> Res<(String, String)> {
    let re = regex::Regex::new(r"^https://[A-Za-z0-9._-]+/[A-Za-z0-9._-]+/([A-Za-z0-9._-]+?)(\.git)?/?$").unwrap();
    let url = url.trim();
    let name = re.captures(url).map(|c| c[1].to_string())
        .filter(|n| !n.starts_with('.') && !n.ends_with('.') && n != "plugins.json")
        .ok_or("Invalid repo URL. Expected https://github.com/<owner>/<repo>")?;
    Ok((url.trim_end_matches('/').trim_end_matches(".git").to_string(), name))
}

async fn download(url: &str, to: &Path) -> Res<()> {
    let http = reqwest::Client::builder().user_agent("qwen4-plugin-manager").timeout(Duration::from_secs(180)).build().map_err(err)?;
    let bytes = http.get(url).send().await.map_err(err)?.error_for_status().map_err(err)?.bytes().await.map_err(err)?;
    std::fs::write(to, bytes).map_err(err)
}

async fn release_binary(url: &str, dest: &Path) -> Res<Option<String>> {
    let Some(repo) = url.strip_prefix("https://github.com/") else { return Ok(None) };
    let http = reqwest::Client::builder().user_agent("qwen4-plugin-manager").timeout(Duration::from_secs(20)).build().map_err(err)?;
    let Ok(resp) = http.get(format!("https://api.github.com/repos/{repo}/releases/latest")).send().await else { return Ok(None) };
    let rel: Value = resp.json().await.unwrap_or_default();
    let asset = rel["assets"].as_array().into_iter().flatten().filter(|a| {
        let n = a["name"].as_str().unwrap_or("").to_lowercase();
        // "darwin" contains "win" as a substring, so exclude Apple builds explicitly;
        // also exclude arm64/aarch64 Windows builds, which can otherwise still pass the x64 keyword
        // check below if their filename also happens to mention "x64" (e.g. "win-arm64-x64-compat.zip")
        n.ends_with(".zip") && n.contains("win") && !n.contains("darwin")
            && !n.contains("arm64") && !n.contains("aarch64")
            && ["x86_64", "amd64", "x64"].iter().any(|k| n.contains(k))
    }).min_by_key(|a| a["name"].as_str().unwrap_or("").len());
    let Some(dl) = asset.and_then(|a| a["browser_download_url"].as_str()) else { return Ok(None) };
    let bin = dest.join("bin");
    std::fs::create_dir_all(&bin).map_err(err)?;
    let zip = dest.join("release.zip");
    download(dl, &zip).await?;
    // Windows ships bsdtar as tar.exe, which reads zip files
    let (code, out) = run("tar", &["-xf", &zip.to_string_lossy(), "-C", &bin.to_string_lossy()], dest, 120).await?;
    let _ = std::fs::remove_file(zip);
    if code != 0 { return Err(format!("unzip failed: {out}")); }
    Ok(Some(format!("Installed release binary from {dl}")))
}

pub async fn install_plugin(url: &str, deps: bool) -> Res<Value> {
    let (url, name) = parse_repo(url)?;
    let _guard = REGISTRY_LOCK.lock().await;
    let plugins = ws().join("plugins");
    std::fs::create_dir_all(&plugins).map_err(err)?;
    let (dest, staging) = (plugins.join(&name), plugins.join(format!(".staging-{name}")));
    let _ = std::fs::remove_dir_all(&staging);
    // clone aside first: a failed re-install must not destroy the working copy
    let (code, out) = run("git", &["clone", "--depth", "1", &url, &staging.to_string_lossy()], &plugins, 120).await?;
    if code != 0 { return Err(format!("git clone failed: {out}")); }
    if dest.exists() { std::fs::remove_dir_all(&dest).map_err(err)?; }
    std::fs::rename(&staging, &dest).map_err(err)?;

    let has = |f: &str| dest.join(f).is_file();
    let detected: Vec<&str> = ["requirements.txt", "pyproject.toml", "package.json", "Cargo.toml", "README.md"].into_iter().filter(|f| has(f)).collect();
    let mut logs = vec!["Cloned via git".to_string()];
    let mut bin_dir = None;
    let python = has("requirements.txt") || has("pyproject.toml");
    if deps && python {
        let (code, out) = run("python", &["-m", "venv", ".venv"], &dest, 120).await?;
        if code != 0 { return Err(format!("venv failed: {out}")); }
        let pip = dest.join(if cfg!(windows) { ".venv/Scripts/pip.exe" } else { ".venv/bin/pip" });
        let a: &[&str] = if has("requirements.txt") { &["install", "-r", "requirements.txt"] } else { &["install", "-e", "."] };
        let (code, _) = run(&pip.to_string_lossy(), a, &dest, 300).await?;
        logs.push(format!("pip install exit={code}"));
    } else if deps {
        if let Some(log) = release_binary(&url, &dest).await? {
            logs.push(log);
            bin_dir = Some(dest.join("bin").to_string_lossy().into_owned());
        }
    }
    let entry = json!({"name": name, "url": url, "path": dest.to_string_lossy(), "bin_dir": bin_dir, "detected": detected, "logs": logs});
    let mut reg = registry();
    reg.retain(|p| p["name"] != name.as_str());
    reg.push(entry.clone());
    save_registry(&reg)?;
    Ok(entry)
}

pub async fn remove_plugin(name: &str) -> Res<bool> {
    let _guard = REGISTRY_LOCK.lock().await;
    let mut reg = registry();
    let before = reg.len();
    reg.retain(|p| p["name"] != name);
    if reg.len() == before { return Ok(false); }
    // derive the path from the name; never delete whatever the JSON file claims
    if let Ok((_, n)) = parse_repo(&format!("https://x/x/{name}")) {
        let _ = std::fs::remove_dir_all(ws().join("plugins").join(n));
    }
    save_registry(&reg)?;
    Ok(true)
}

pub fn plugin_prompt(entry: &Value, task: &str) -> String {
    let (name, path) = (entry["name"].as_str().unwrap_or(""), Path::new(entry["path"].as_str().unwrap_or("")));
    let doc = [path.join("skills").join(name).join("SKILL.md"), path.join("SKILL.md"), path.join("README.md")]
        .iter().find_map(|p| std::fs::read_to_string(p).ok());
    let loc = entry["bin_dir"].as_str().or(entry["path"].as_str()).unwrap_or("");
    let mut out = format!("[Plugin: {name}]\n\nLocation: {loc}");
    if let Some(d) = doc { out += &format!("\n\nInstructions:\n{}", d.chars().take(3500).collect::<String>()); }
    if !task.is_empty() { out += &format!("\n\nUser task: {task}"); }
    out
}

pub fn find_plugin(name: &str) -> Option<Value> {
    registry().into_iter().find(|p| p["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

// ---------- MCP ----------

/// One dispatcher for both transports. `None` means notification (no reply).
pub async fn mcp(req: &Value, auto_approve: bool) -> Option<Value> {
    let id = req.get("id")?.clone();
    let p = &req["params"];
    let result: Result<Value, (i32, String)> = match req["method"].as_str().unwrap_or("") {
        "initialize" => Ok(json!({"protocolVersion": "2024-11-05", "capabilities": {"tools": {}, "prompts": {}},
            "serverInfo": {"name": "qwen4-terminal-mcp", "version": "2.0"}})),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tool_list()})),
        "prompts/list" => Ok(json!({"prompts": registry().iter().map(|e| json!({"name": e["name"],
            "description": format!("Use installed plugin {}", e["name"].as_str().unwrap_or("")),
            "arguments": [{"name": "task", "required": false}]})).collect::<Vec<_>>()})),
        "prompts/get" => match find_plugin(p["name"].as_str().unwrap_or("")) {
            Some(e) => Ok(json!({"messages": [{"role": "user", "content": {"type": "text",
                "text": plugin_prompt(&e, p["arguments"]["task"].as_str().unwrap_or(""))}}]})),
            None => Err((-32602, "Unknown plugin prompt".into())),
        },
        "tools/call" => {
            let name = p["name"].as_str().unwrap_or("");
            let mut args = if p["arguments"].is_object() { p["arguments"].clone() } else { json!({}) };
            if auto_approve { args["approved"] = true.into(); }
            Ok(match call_tool(name, &args).await {
                Ok(t) => json!({"content": [{"type": "text", "text": t}]}),
                Err(e) => json!({"isError": true, "content": [{"type": "text", "text": e}]}),
            })
        }
        m => Err((-32601, format!("Method not found: {m}"))),
    };
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    })
}

pub async fn stdio() -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(ws().join("workspace"))?;
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut out = tokio::io::stdout();
    while let Some(line) = lines.next_line().await? {
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(req) => mcp(&req, false).await,
            Err(_) if line.trim().is_empty() => None,
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}})),
        };
        if let Some(r) = reply {
            out.write_all(format!("{r}\n").as_bytes()).await?;
            out.flush().await?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionMode {
    Ask,
    AutoEdit,
    FullAuto,
}

impl PermissionMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto_edit" | "auto-edit" | "autoedit" => Self::AutoEdit,
            "full_auto" | "full-auto" | "fullauto" => Self::FullAuto,
            _ => Self::Ask,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::AutoEdit => "auto_edit",
            Self::FullAuto => "full_auto",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionDecision {
    Allow,
    AskUser(String),
}

/// Hard safety floor: dangerous shell commands always pause even in `FullAuto`.
pub fn destructive_command_reason(cmd: &str) -> Option<String> {
    const PATTERNS: &[(&str, &str)] = &[
        (r"(?i)\brm\s+-[a-z]*r[a-z]*f|\brm\s+-[a-z]*f[a-z]*r", "recursive force delete (rm -rf)"),
        (r"(?i)remove-item\b[^\n]*-recurse[^\n]*-force|remove-item\b[^\n]*-force[^\n]*-recurse", "recursive force delete (Remove-Item)"),
        (r"(?i)\bdel\s+/s\b|\brd\s+/s\s+/q\b|\brmdir\s+/s\b", "recursive Windows delete"),
        (r"(?i)\bformat\s+[a-z]:|\bdiskpart\b", "disk formatting command"),
        (r"(?i)\bgit\s+reset\s+--hard\b|\bgit\s+clean\s+-[a-z]*f", "destructive git reset/clean"),
        (r"(?i)\bgit\s+push\s+[^\n]*(--force|-f)\b", "force git push"),
        (r"(?i)\breg\s+(add|delete)\b|\bset-itemproperty\s+hklm:", "Windows registry modification"),
        (r"(?i)\bstop-process\b|\btaskkill\s+/f\b", "force-killing system processes"),
    ];
    for (pat, label) in PATTERNS {
        if regex::Regex::new(pat).map(|r| r.is_match(cmd)).unwrap_or(false) {
            return Some(format!("Safety floor: {label}"));
        }
    }
    None
}

/// Decide whether a tool invocation can execute immediately or must prompt the user.
pub fn classify_action(name: &str, args: &Value, root: &Path, mode: PermissionMode) -> ActionDecision {
    if matches!(name, "browser_open" | "browser_click" | "browser_type" | "browser_select" | "browser_key") {
        return match mode {
            PermissionMode::FullAuto => ActionDecision::Allow,
            PermissionMode::Ask | PermissionMode::AutoEdit => ActionDecision::AskUser(format!("Confirm browser action: {name}")),
        };
    }
    let is_write = matches!(name, "import_animal" | "write_file" | "edit_file" | "replace_symbol_body" | "rename_symbol");
    let is_cmd = matches!(name, "run_command" | "install_plugin");

    if !is_write && !is_cmd {
        return ActionDecision::Allow;
    }
    if is_write {
        if let Some(rel) = args["path"].as_str() {
            if let Err(e) = safe_path(root, rel) {
                return ActionDecision::AskUser(format!("Safety floor: path escapes workspace ({e})"));
            }
        }
        return match mode {
            PermissionMode::Ask => ActionDecision::AskUser(format!("Confirm edit: {name}")),
            PermissionMode::AutoEdit | PermissionMode::FullAuto => ActionDecision::Allow,
        };
    }
    // Command / plugin install
    if name == "run_command" {
        if let Some(cmd) = args["command"].as_str() {
            if let Some(reason) = destructive_command_reason(cmd) {
                return ActionDecision::AskUser(reason);
            }
        }
    }
    match mode {
        PermissionMode::Ask | PermissionMode::AutoEdit => ActionDecision::AskUser(format!("Confirm command: {name}")),
        PermissionMode::FullAuto => ActionDecision::Allow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repo_names_cannot_traverse() {
        assert!(parse_repo("https://github.com/x/..").is_err());
        assert!(parse_repo("https://github.com/x/.").is_err());
        assert_eq!(parse_repo("https://github.com/a/b.git").unwrap().1, "b");
    }
    #[test]
    fn sandbox_blocks_escapes() {
        let root = std::env::temp_dir().join(format!("q4-sb-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        assert!(safe_path(&root, "new/file.txt").is_ok());
        assert!(safe_path(&root, "../x").is_err());
        assert!(safe_path(&root, "nope/../../x").is_err());
        assert!(safe_path(&root, "/etc/passwd").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", root.join("link")).unwrap();
            std::os::unix::fs::symlink("/tmp/q4-missing", root.join("dangling")).unwrap();
            assert!(safe_path(&root, "link/passwd").is_err());
            assert!(safe_path(&root, "dangling").is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn safety_floor_enforced_across_modes() {
        let root = std::env::temp_dir().join(format!("q4-sf-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();

        let safe_edit = json!({"path": "src/app.rs", "content": "x"});
        let escape_edit = json!({"path": "../outside.rs", "content": "x"});
        let normal_cmd = json!({"command": "cargo test"});
        let bad_cmd = json!({"command": "git push --force origin main"});
        let bad_ps = json!({"command": "Remove-Item foo -Recurse -Force"});

        assert!(matches!(classify_action("write_file", &safe_edit, &root, PermissionMode::Ask), ActionDecision::AskUser(_)));
        assert_eq!(classify_action("write_file", &safe_edit, &root, PermissionMode::AutoEdit), ActionDecision::Allow);
        assert!(matches!(classify_action("write_file", &escape_edit, &root, PermissionMode::FullAuto), ActionDecision::AskUser(_)));

        assert!(matches!(classify_action("run_command", &normal_cmd, &root, PermissionMode::AutoEdit), ActionDecision::AskUser(_)));
        assert_eq!(classify_action("run_command", &normal_cmd, &root, PermissionMode::FullAuto), ActionDecision::Allow);
        assert_eq!(classify_action("browser_click", &json!({"ref": "forge-1"}), &root, PermissionMode::FullAuto), ActionDecision::Allow);
        assert_eq!(classify_action("browser_type", &json!({"ref": "forge-1", "text": "AI"}), &root, PermissionMode::FullAuto), ActionDecision::Allow);
        assert!(matches!(classify_action("browser_click", &json!({"ref": "forge-1"}), &root, PermissionMode::Ask), ActionDecision::AskUser(_)));
        assert!(matches!(classify_action("run_command", &bad_cmd, &root, PermissionMode::FullAuto), ActionDecision::AskUser(_)));
        assert!(matches!(classify_action("run_command", &bad_ps, &root, PermissionMode::FullAuto), ActionDecision::AskUser(_)));

        let _ = std::fs::remove_dir_all(root);
    }
}

/// Spawn `desktop/browser/execute_runner.mjs` in an isolated child process with
/// stripped environment, heap cap, and hard kill-on-timeout.
pub async fn run_execute_js(code: &str, timeout_ms: u64) -> Res<String> {
    let hub = crate::browser_hub::global_hub()
        .ok_or_else(|| "Browser RPC Hub is not started yet.".to_string())?;
    let root = ws();
    let runner = root
        .parent()
        .ok_or("Forge root unavailable")?
        .join("desktop/browser/execute_runner.mjs");
    if !runner.exists() {
        return Err("execute_runner.mjs not found.".into());
    }

    let mut cmd = Command::new("node");
    cmd.arg("--max-old-space-size=128")
        .arg(&runner)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for k in ["PATH", "Path", "SystemRoot", "TEMP", "TMP"] {
        if let Ok(v) = std::env::var(k) {
            cmd.env(k, v);
        }
    }

    let mut child = cmd.spawn().map_err(err)?;
    let pid = child.id();
    let payload = json!({
        "code": code,
        "rpc_url": hub.rpc_url,
        "rpc_token": hub.token,
        "timeout_ms": timeout_ms,
    });
    if let Some(mut stdin) = child.stdin.take() {
        let bytes = serde_json::to_vec(&payload).map_err(err)?;
        stdin.write_all(&bytes).await.map_err(err)?;
        drop(stdin);
    }

    let out = child.stdout.take().unwrap();
    let err_out = child.stderr.take().unwrap();
    let limit = Duration::from_millis(timeout_ms + 2_000);
    let done = tokio::time::timeout(limit, async {
        tokio::join!(child.wait(), capped(out, 512 * 1024), capped(err_out, 8 * 1024))
    })
    .await;

    match done {
        Ok((_status, stdout, stderr)) => {
            if !stdout.is_empty() {
                Ok(String::from_utf8_lossy(&stdout).into_owned())
            } else {
                Err(format!("execute failed: {}", String::from_utf8_lossy(&stderr)))
            }
        }
        Err(_) => {
            if let (true, Some(pid)) = (cfg!(windows), pid) {
                let _ = Command::new("taskkill")
                    .args(["/T", "/F", "/PID", &pid.to_string()])
                    .output()
                    .await;
            }
            Err(format!("execute timed out after {timeout_ms}ms and was terminated."))
        }
    }
}
