use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

use super::manager::BrowserTabManager;

/// Shared correlated RPC request envelope (matches BrowserRPC in src/browser_hub.rs).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BrowserRpcRequest {
    pub request_id: String,
    pub tab_id: Option<String>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
}

fn default_timeout_ms() -> u64 {
    15_000
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BrowserRpcError {
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BrowserRpcResponse {
    pub request_id: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<BrowserRpcError>,
    pub elapsed_ms: u64,
}

impl BrowserRpcResponse {
    pub fn ok(request_id: String, result: Value, elapsed_ms: u64) -> Self {
        Self {
            request_id,
            ok: true,
            result: Some(result),
            error: None,
            elapsed_ms,
        }
    }

    pub fn err(request_id: String, code: &str, message: impl Into<String>, elapsed_ms: u64) -> Self {
        Self {
            request_id,
            ok: false,
            result: None,
            error: Some(BrowserRpcError {
                code: code.to_string(),
                message: message.into(),
            }),
            elapsed_ms,
        }
    }
}

#[derive(Clone, Debug)]
struct RpcEndpoint {
    addr: String, // "127.0.0.1:<port>"
    token: String,
}

fn load_endpoint(workspace_root: &Path) -> Option<RpcEndpoint> {
    let parse = |raw_url: &str, token: &str| -> Option<RpcEndpoint> {
        let host_port = raw_url
            .trim()
            .strip_prefix("http://")?
            .trim_end_matches('/')
            .to_string();
        if !host_port.starts_with("127.0.0.1:") || token.is_empty() {
            return None;
        }
        Some(RpcEndpoint {
            addr: host_port,
            token: token.to_string(),
        })
    };

    if let (Ok(u), Ok(t)) = (
        std::env::var("FORGE_BROWSER_RPC_URL"),
        std::env::var("FORGE_BROWSER_RPC_TOKEN"),
    ) {
        if let Some(ep) = parse(&u, &t) {
            return Some(ep);
        }
    }

    let meta_path: PathBuf = workspace_root
        .join("Qwen4_Workspace")
        .join("embedded_browser_profile")
        .join("forge-rpc.json");
    let raw = std::fs::read_to_string(meta_path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    parse(val["rpc_url"].as_str()?, val["token"].as_str()?)
}

fn http_loopback_json(
    ep: &RpcEndpoint,
    method: &str,
    path: &str,
    body: Option<&str>,
    read_timeout: Duration,
) -> Result<(u16, String), String> {
    let mut stream = TcpStream::connect(&ep.addr).map_err(|e| format!("connect: {e}"))?;
    let _ = stream.set_read_timeout(Some(read_timeout));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let payload = body.unwrap_or("");
    let req = if body.is_some() {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nX-Forge-Browser-Token: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            ep.addr,
            ep.token,
            payload.len()
        )
    } else {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nX-Forge-Browser-Token: {}\r\nConnection: close\r\n\r\n",
            ep.addr, ep.token
        )
    };
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write: {e}"))?;

    let mut resp = String::new();
    stream
        .read_to_string(&mut resp)
        .map_err(|e| format!("read: {e}"))?;

    let (head, body_out) = resp
        .split_once("\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response".to_string())?;
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Ok((status, body_out.to_string()))
}

fn dispatch(app: &AppHandle, req: BrowserRpcRequest) -> BrowserRpcResponse {
    let started = Instant::now();
    let elapsed = || started.elapsed().as_millis() as u64;
    let mgr = app.state::<BrowserTabManager>();

    match req.method.as_str() {
        "tabs.list" => {
            let tabs = mgr.list_tabs();
            BrowserRpcResponse::ok(req.request_id, serde_json::to_value(tabs).unwrap_or(json!([])), elapsed())
        }
        "tabs.open" => {
            let url = req.params["url"].as_str().unwrap_or("");
            let reuse = req.params["reuse"].as_bool().unwrap_or(false);
            match mgr.open_tab(app, url, None, reuse) {
                Ok(tab) => {
                    let _ = app.emit("forge-browser-open-tab", &tab);
                    BrowserRpcResponse::ok(req.request_id, serde_json::to_value(tab).unwrap_or(json!({})), elapsed())
                }
                Err(e) => BrowserRpcResponse::err(req.request_id, "NAVIGATION_BLOCKED", e, elapsed()),
            }
        }
        "tabs.focus" => {
            let Some(tab_id) = req.tab_id.as_deref() else {
                return BrowserRpcResponse::err(req.request_id, "INVALID_PARAMS", "Missing tab_id.", elapsed());
            };
            match mgr.focus_tab(app, tab_id, None) {
                Ok(tab) => BrowserRpcResponse::ok(req.request_id, serde_json::to_value(tab).unwrap_or(json!({})), elapsed()),
                Err(e) => BrowserRpcResponse::err(req.request_id, "TAB_NOT_FOUND", e, elapsed()),
            }
        }
        "tabs.close" => {
            let Some(tab_id) = req.tab_id.as_deref() else {
                return BrowserRpcResponse::err(req.request_id, "INVALID_PARAMS", "Missing tab_id.", elapsed());
            };
            match mgr.close_tab(app, tab_id) {
                Ok(next) => BrowserRpcResponse::ok(req.request_id, json!({ "closed": tab_id, "next": next }), elapsed()),
                Err(e) => BrowserRpcResponse::err(req.request_id, "TAB_NOT_FOUND", e, elapsed()),
            }
        }
        "navigation.navigate" => {
            let Some(tab_id) = req.tab_id.as_deref() else {
                return BrowserRpcResponse::err(req.request_id, "INVALID_PARAMS", "Missing tab_id.", elapsed());
            };
            let url = req.params["url"].as_str().unwrap_or("");
            match mgr.navigate(app, tab_id, url) {
                Ok(tab) => BrowserRpcResponse::ok(req.request_id, serde_json::to_value(tab).unwrap_or(json!({})), elapsed()),
                Err(e) => BrowserRpcResponse::err(req.request_id, "NAVIGATION_BLOCKED", e, elapsed()),
            }
        }
        "navigation.back" | "navigation.forward" | "navigation.reload" => {
            let Some(tab_id) = req.tab_id.as_deref() else {
                return BrowserRpcResponse::err(req.request_id, "INVALID_PARAMS", "Missing tab_id.", elapsed());
            };
            let action = req.method.strip_prefix("navigation.").unwrap_or("reload");
            match mgr.nav_action(app, tab_id, action) {
                Ok(()) => BrowserRpcResponse::ok(req.request_id, json!({ "ok": true }), elapsed()),
                Err(e) => BrowserRpcResponse::err(req.request_id, "INTERNAL", e, elapsed()),
            }
        }
        "browser.get_info" | "browser.get_url" => {
            let Some(tab_id) = req.tab_id.as_deref() else {
                return BrowserRpcResponse::err(req.request_id, "INVALID_PARAMS", "Missing tab_id.", elapsed());
            };
            match mgr.list_tabs().into_iter().find(|t| t.id == tab_id) {
                Some(tab) => {
                    let res = if req.method == "browser.get_url" {
                        json!({ "url": tab.url })
                    } else {
                        serde_json::to_value(tab).unwrap_or(json!({}))
                    };
                    BrowserRpcResponse::ok(req.request_id, res, elapsed())
                }
                None => BrowserRpcResponse::err(req.request_id, "TAB_NOT_FOUND", format!("No tab {tab_id}"), elapsed()),
            }
        }
        "browser.evaluate" => {
            let Some(tab_id) = req.tab_id.as_deref() else {
                return BrowserRpcResponse::err(req.request_id, "INVALID_PARAMS", "Missing tab_id.", elapsed());
            };
            let script = req.params["script"].as_str().unwrap_or("null");
            match mgr.eval_js_with_result(app, tab_id, script, req.timeout_ms) {
                Ok(value) => BrowserRpcResponse::ok(req.request_id, json!({ "tab": tab_id, "value": value }), elapsed()),
                Err(e) => BrowserRpcResponse::err(req.request_id, "INTERNAL", e, elapsed()),
            }
        }
        "browser.scroll" => {
            let Some(tab_id) = req.tab_id.as_deref() else {
                return BrowserRpcResponse::err(req.request_id, "INVALID_PARAMS", "Missing tab_id.", elapsed());
            };
            let delta = req.params["deltaY"].as_f64().unwrap_or(500.0).clamp(-3000.0, 3000.0);
            let script = format!("window.scrollBy(0, {delta}); ({{\"scrollY\": Math.round(window.scrollY)}})");
            match mgr.eval_js_with_result(app, tab_id, &script, req.timeout_ms.min(8_000)) {
                Ok(value) => BrowserRpcResponse::ok(req.request_id, value, elapsed()),
                Err(e) => BrowserRpcResponse::err(req.request_id, "INTERNAL", e, elapsed()),
            }
        }
        "browser.snapshot" | "browser.find" | "browser.click" | "browser.fill" | "browser.fill_form"
        | "browser.select" | "browser.check" | "browser.press" | "browser.wait"
        | "browser.page_state" | "browser.extract_cards" | "browser.search_jobs" | "browser.apply_filter" => {
            let Some(tab_id) = req.tab_id.as_deref() else {
                return BrowserRpcResponse::err(req.request_id, "INVALID_PARAMS", "Missing tab_id.", elapsed());
            };
            let dom_method = req.method.strip_prefix("browser.").unwrap_or("");
            let is_wait = dom_method == "wait";
            let wait_timeout = req.params["timeoutMs"].as_u64().unwrap_or(5_000).clamp(200, 15_000);
            let params_json = serde_json::to_string(&req.params).unwrap_or_else(|_| "{}".into());
            let tab_json = serde_json::to_string(tab_id).unwrap_or_else(|_| "\"\"".into());
            // window.__forgeDom is auto-injected via initialization_script (avoid back-to-back eval calls).
            let script = format!(
                "(() => {{ if (!window.__forgeDom) return {{ ok: false, code: 'INTERNAL', message: 'DOM engine not injected yet' }}; const p = {params_json}; const t = {tab_json}; const d = window.__forgeDom; if ('{dom_method}' === 'snapshot') return d.snapshot({{ tab_id: t, maxElements: p.maxElements, maxTextBytes: p.maxTextBytes }}); if ('{dom_method}' === 'find') return d.find(p.text); if ('{dom_method}' === 'click') return d.click(p.ref, {{ generation: p.generation }}); if ('{dom_method}' === 'fill') return d.fill(p.ref, p.value, {{ generation: p.generation }}); if ('{dom_method}' === 'fill_form') return d.fill_form(p.fields || [], {{ generation: p.generation }}); if ('{dom_method}' === 'select') return d.select(p.ref, p.values, p.by, {{ generation: p.generation }}); if ('{dom_method}' === 'check') return d.check(p.ref, p.checked, {{ generation: p.generation }}); if ('{dom_method}' === 'page_state') return d.page_state(); if ('{dom_method}' === 'extract_cards') return d.extract_cards(p); if ('{dom_method}' === 'search_jobs') return d.search_jobs(p); if ('{dom_method}' === 'apply_filter') return d.apply_filter(p); if ('{dom_method}' === 'wait') return {{ ok: document.readyState !== 'loading', readyState: document.readyState, url: location.href, title: document.title }}; if ('{dom_method}' === 'press') {{ const el = document.activeElement; const k = String(p.key || 'Enter'); if (el) el.dispatchEvent(new KeyboardEvent('keydown', {{ key: k, bubbles: true }})); if (k === 'Enter' && el && el.form) el.form.requestSubmit ? el.form.requestSubmit() : el.form.submit(); return {{ ok: true, key: k }}; }} return {{ ok: false, code: 'INVALID_PARAMS', message: 'Unsupported DOM method: {dom_method}' }}; }})()"
            );
            let _ = (is_wait, wait_timeout);
            match mgr.eval_js_with_result(app, tab_id, &script, req.timeout_ms.min(8_000)) {
                Ok(val) => {
                    if val["ok"] == false {
                        BrowserRpcResponse::err(
                            req.request_id,
                            val["code"].as_str().unwrap_or("INTERNAL"),
                            val["message"].as_str().unwrap_or("DOM action failed"),
                            elapsed(),
                        )
                    } else {
                        BrowserRpcResponse::ok(req.request_id, val, elapsed())
                    }
                }
                Err(e) => BrowserRpcResponse::err(req.request_id, "INTERNAL", e, elapsed()),
            }
        }
        other => BrowserRpcResponse::err(
            req.request_id,
            "INVALID_PARAMS",
            format!("Unsupported RPC method: {other}"),
            elapsed(),
        ),
    }
}

/// Spawn the background loop connecting Tauri's BrowserTabManager to the backend's BrowserRpcHub.
pub fn start_host_bridge(app: AppHandle, workspace_root: PathBuf) {
    std::thread::spawn(move || {
        loop {
            let Some(ep) = load_endpoint(&workspace_root) else {
                std::thread::sleep(Duration::from_millis(800));
                continue;
            };
            match http_loopback_json(&ep, "GET", "/host/poll", None, Duration::from_secs(20)) {
                Ok((200, body)) => {
                    if let Ok(val) = serde_json::from_str::<Value>(&body) {
                        if let Some(req_val) = val.get("request").filter(|v| !v.is_null()) {
                            if let Ok(req) = serde_json::from_value::<BrowserRpcRequest>(req_val.clone()) {
                                // Run WebView2 creation/navigation/eval dispatch on the main UI thread
                                // without ever blocking the main thread on recv_timeout.
                                let resp = if req.method == "browser.evaluate"
                                    || req.method == "browser.scroll"
                                    || req.method.starts_with("browser.")
                                {
                                    // eval_js_with_result uses with_webview (async UI dispatch) and
                                    // waits for the COM callback on THIS background thread.
                                    dispatch(&app, req)
                                } else {
                                    let (tx, rx) = std::sync::mpsc::channel();
                                    let app_mt = app.clone();
                                    let req_id_err = req.request_id.clone();
                                    if app
                                        .run_on_main_thread(move || {
                                            let _ = tx.send(dispatch(&app_mt, req));
                                        })
                                        .is_ok()
                                    {
                                        rx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| {
                                            BrowserRpcResponse::err(req_id_err, "TIMEOUT", "Main-thread browser call timed out.", 5_000)
                                        })
                                    } else {
                                        BrowserRpcResponse::err(req_id_err, "INTERNAL", "Failed to dispatch to main thread.", 0)
                                    }
                                };
                                if let Ok(json_body) = serde_json::to_string(&resp) {
                                    let _ = http_loopback_json(
                                        &ep,
                                        "POST",
                                        "/host/reply",
                                        Some(&json_body),
                                        Duration::from_secs(5),
                                    );
                                }
                            }
                        }
                    }
                }
                Ok((401, _)) | Err(_) => {
                    std::thread::sleep(Duration::from_millis(750));
                }
                Ok(_) => {
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
        }
    });
}
