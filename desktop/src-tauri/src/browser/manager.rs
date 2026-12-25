use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Webview, WebviewUrl};

use super::download::{emit_download, DownloadEvent};
use super::events::{emit_nav, emit_new_tab_request, NavEvent, NewTabRequest};
use super::navigation::{validate_http_url, NavAction};
use super::profile::ProfileLock;
use super::tab::{next_tab_id, BrowserTab, TabBounds};

/// Cap simultaneous native child WebViews to keep memory bounded.
pub const MAX_LIVE_WEBVIEWS: usize = 4;

struct InnerState {
    tabs: HashMap<String, BrowserTab>,
    order: Vec<String>,
    active_tab_id: Option<String>,
    last_bounds: Option<TabBounds>,
}

/// Single owner of all native WebView2 child tabs, visibility invariants, and bounds.
pub struct BrowserTabManager {
    state: Arc<Mutex<InnerState>>,
    _profile_lock: Option<ProfileLock>,
    pub data_dir: PathBuf,
}

impl BrowserTabManager {
    pub fn new(workspace_root: &std::path::Path) -> Self {
        let (lock, data_dir) = match ProfileLock::acquire(workspace_root) {
            Ok(l) => {
                let dir = l.data_dir.clone();
                (Some(l), dir)
            }
            Err(err) => {
                eprintln!("[forge browser] {err}");
                let fallback = workspace_root
                    .join("Qwen4_Workspace")
                    .join("embedded_browser_profile")
                    .join("webview2");
                (None, fallback)
            }
        };
        Self {
            state: Arc::new(Mutex::new(InnerState {
                tabs: HashMap::new(),
                order: Vec::new(),
                active_tab_id: None,
                last_bounds: None,
            })),
            _profile_lock: lock,
            data_dir,
        }
    }

    pub fn list_tabs(&self) -> Vec<BrowserTab> {
        let st = self.state.lock().unwrap();
        st.order
            .iter()
            .filter_map(|id| st.tabs.get(id).cloned())
            .collect()
    }

    /// Ensure exactly one tab is visible at `bounds`; hide all others.
    pub fn focus_tab(&self, app: &AppHandle, tab_id: &str, bounds: Option<TabBounds>) -> Result<BrowserTab, String> {
        let effective_bounds = {
            let mut st = self.state.lock().unwrap();
            if !st.tabs.contains_key(tab_id) {
                return Err(format!("TAB_NOT_FOUND: {tab_id}"));
            }
            if let Some(b) = bounds {
                st.last_bounds = Some(b);
            }
            let b = st.last_bounds.clone();
            // Hide previously active WebView first (strict visibility invariant).
            for (id, t) in st.tabs.iter_mut() {
                t.active = id == tab_id;
            }
            st.active_tab_id = Some(tab_id.to_string());
            b
        };

        self.hide_all(app, Some(tab_id));

        let tab = {
            let st = self.state.lock().unwrap();
            st.tabs.get(tab_id).cloned().ok_or("TAB_NOT_FOUND")?
        };

        if !tab.instantiated {
            let has_host_bounds = effective_bounds.is_some();
            // Default to the right pane (never 0,0 covering the chat) when no host rect arrived yet.
            let b = effective_bounds.clone().unwrap_or_else(|| {
                if let Some(win) = app.get_window("main") {
                    let scale = win.scale_factor().unwrap_or(1.0).max(0.5);
                    if let Ok(sz) = win.inner_size() {
                        let lw = sz.width as f64 / scale;
                        let lh = sz.height as f64 / scale;
                        let x = (lw * 0.54).round();
                        return TabBounds {
                            x,
                            y: 84.0,
                            width: (lw - x).max(320.0),
                            height: (lh - 110.0).max(240.0),
                            scale_factor: scale,
                        };
                    }
                }
                TabBounds {
                    x: 760.0,
                    y: 84.0,
                    width: 680.0,
                    height: 760.0,
                    scale_factor: 1.0,
                }
            });
            self.instantiate_webview(app, &tab, &b)?;
            // Wait hidden until BrowserPane docks and sends exact hostRef bounds.
            if !has_host_bounds {
                if let Some(wv) = app.get_webview(&tab.webview_label) {
                    let _ = wv.hide();
                }
            }
        } else if let Some(wv) = app.get_webview(&tab.webview_label) {
            if let Some(b) = effective_bounds {
                if b.is_visible() {
                    let (x, y, w, h) = b.clamped();
                    let _ = wv.set_position(LogicalPosition::new(x, y));
                    let _ = wv.set_size(LogicalSize::new(w, h));
                    let _ = wv.show();
                } else {
                    let _ = wv.hide();
                }
            } else {
                let _ = wv.show();
            }
        }

        let st = self.state.lock().unwrap();
        st.tabs.get(tab_id).cloned().ok_or_else(|| "TAB_NOT_FOUND".to_string())
    }

    pub fn open_tab(
        &self,
        app: &AppHandle,
        raw_url: &str,
        bounds: Option<TabBounds>,
        _reuse_existing: bool,
    ) -> Result<BrowserTab, String> {
        let parsed = validate_http_url(raw_url)?;
        let normalized = parsed.to_string();

        // Always reuse an existing tab on the same host (prevents duplicate indeed.com tabs).
        let target_host = parsed.host_str().map(str::to_ascii_lowercase);
        let existing_same_host = {
            let st = self.state.lock().unwrap();
            st.tabs
                .values()
                .find(|t| {
                    if t.url == normalized {
                        return true;
                    }
                    if let (Some(want), Ok(tu)) = (target_host.as_deref(), validate_http_url(&t.url)) {
                        return tu.host_str().map(str::to_ascii_lowercase).as_deref() == Some(want);
                    }
                    false
                })
                .map(|t| (t.id.clone(), t.url == normalized))
        };
        if let Some((id, exact_url)) = existing_same_host {
            if !exact_url {
                let _ = self.navigate(app, &id, &normalized);
            }
            return self.focus_tab(app, &id, bounds);
        }

        // Evict oldest inactive instantiated WebView if we hit MAX_LIVE_WEBVIEWS.
        let evict_label = {
            let mut st = self.state.lock().unwrap();
            let live_count = st.tabs.values().filter(|t| t.instantiated).count();
            if live_count >= MAX_LIVE_WEBVIEWS {
                let victim = st
                    .order
                    .iter()
                    .find(|id| {
                        Some((*id).as_str()) != st.active_tab_id.as_deref()
                            && st.tabs.get(*id).map(|t| t.instantiated).unwrap_or(false)
                    })
                    .cloned();
                if let Some(vid) = victim {
                    if let Some(vt) = st.tabs.get_mut(&vid) {
                        vt.instantiated = false;
                        Some(vt.webview_label.clone())
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(label) = evict_label {
            if let Some(wv) = app.get_webview(&label) {
                let _ = wv.close();
            }
        }

        let id = next_tab_id();
        let tab = BrowserTab::new(id.clone(), normalized);
        {
            let mut st = self.state.lock().unwrap();
            st.order.push(id.clone());
            st.tabs.insert(id.clone(), tab);
        }

        self.focus_tab(app, &id, bounds)
    }

    pub fn close_tab(&self, app: &AppHandle, tab_id: &str) -> Result<Option<BrowserTab>, String> {
        let (label, next_active) = {
            let mut st = self.state.lock().unwrap();
            let Some(removed) = st.tabs.remove(tab_id) else {
                return Err(format!("TAB_NOT_FOUND: {tab_id}"));
            };
            st.order.retain(|id| id != tab_id);
            let next = if st.active_tab_id.as_deref() == Some(tab_id) {
                st.active_tab_id = st.order.last().cloned();
                st.active_tab_id.clone()
            } else {
                None
            };
            (removed.webview_label, next)
        };

        if let Some(wv) = app.get_webview(&label) {
            let _ = wv.close();
        }

        if let Some(next_id) = next_active {
            Ok(Some(self.focus_tab(app, &next_id, None)?))
        } else {
            Ok(None)
        }
    }

    pub fn set_bounds(&self, app: &AppHandle, tab_id: &str, bounds: TabBounds) -> Result<(), String> {
        let (label, is_active) = {
            let mut st = self.state.lock().unwrap();
            st.last_bounds = Some(bounds.clone());
            let Some(tab) = st.tabs.get(tab_id) else {
                return Err(format!("TAB_NOT_FOUND: {tab_id}"));
            };
            (tab.webview_label.clone(), tab.active)
        };

        if let Some(wv) = app.get_webview(&label) {
            if is_active && bounds.is_visible() {
                let (x, y, w, h) = bounds.clamped();
                let _ = wv.set_position(LogicalPosition::new(x, y));
                let _ = wv.set_size(LogicalSize::new(w, h));
                let _ = wv.show();
            } else {
                let _ = wv.hide();
            }
        }
        Ok(())
    }

    pub fn hide_all(&self, app: &AppHandle, except_tab_id: Option<&str>) {
        let labels: Vec<String> = {
            let st = self.state.lock().unwrap();
            st.tabs
                .iter()
                .filter(|(id, t)| t.instantiated && Some(id.as_str()) != except_tab_id)
                .map(|(_, t)| t.webview_label.clone())
                .collect()
        };
        for label in labels {
            if let Some(wv) = app.get_webview(&label) {
                let _ = wv.hide();
            }
        }
    }

    pub fn navigate(&self, app: &AppHandle, tab_id: &str, raw_url: &str) -> Result<BrowserTab, String> {
        let parsed = validate_http_url(raw_url)?;
        let label = {
            let mut st = self.state.lock().unwrap();
            let Some(tab) = st.tabs.get_mut(tab_id) else {
                return Err(format!("TAB_NOT_FOUND: {tab_id}"));
            };
            tab.url = parsed.to_string();
            tab.loading = true;
            tab.generation += 1;
            tab.webview_label.clone()
        };
        let wv: Webview = app
            .get_webview(&label)
            .ok_or_else(|| format!("WebView not live for tab {tab_id}"))?;
        wv.navigate(parsed).map_err(|e| format!("navigate failed: {e}"))?;
        let st = self.state.lock().unwrap();
        st.tabs.get(tab_id).cloned().ok_or_else(|| "TAB_NOT_FOUND".to_string())
    }

    pub fn nav_action(&self, app: &AppHandle, tab_id: &str, action: &str) -> Result<(), String> {
        let nav = NavAction::parse(action)?;
        let label = {
            let st = self.state.lock().unwrap();
            st.tabs
                .get(tab_id)
                .map(|t| t.webview_label.clone())
                .ok_or_else(|| format!("TAB_NOT_FOUND: {tab_id}"))?
        };
        let wv = app
            .get_webview(&label)
            .ok_or_else(|| format!("WebView not live for tab {tab_id}"))?;
        wv.eval(nav.js()).map_err(|e| format!("nav action failed: {e}"))
    }

    pub fn eval_js(&self, app: &AppHandle, tab_id: &str, script: &str) -> Result<(), String> {
        let label = {
            let st = self.state.lock().unwrap();
            st.tabs
                .get(tab_id)
                .map(|t| t.webview_label.clone())
                .ok_or_else(|| format!("TAB_NOT_FOUND: {tab_id}"))?
        };
        let wv = app
            .get_webview(&label)
            .ok_or_else(|| format!("WebView not live for tab {tab_id}"))?;
        wv.eval(script).map_err(|e| format!("eval failed: {e}"))
    }

    /// Execute JS in the native WebView2 and return its serialized JSON result without
    /// exposing the RPC bearer token to untrusted page scripts.
    #[cfg(windows)]
    pub fn eval_js_with_result(
        &self,
        app: &AppHandle,
        tab_id: &str,
        script: &str,
        timeout_ms: u64,
    ) -> Result<serde_json::Value, String> {
        use std::sync::mpsc;
        use std::time::Duration;
        use webview2_com::ExecuteScriptCompletedHandler;

        let label = {
            let st = self.state.lock().unwrap();
            st.tabs
                .get(tab_id)
                .map(|t| t.webview_label.clone())
                .ok_or_else(|| format!("TAB_NOT_FOUND: {tab_id}"))?
        };
        let wv = app
            .get_webview(&label)
            .ok_or_else(|| format!("WebView not live for tab {tab_id}"))?;

        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        let js = script.to_string();
        wv.with_webview(move |platform| {
            let controller = platform.controller();
            let core = match unsafe { controller.CoreWebView2() } {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(Err(format!("CoreWebView2 error: {e}")));
                    return;
                }
            };
            let wide: Vec<u16> = js.encode_utf16().chain(std::iter::once(0)).collect();
            let tx_cb = tx.clone();
            let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, result| {
                if let Err(e) = hr {
                    let _ = tx_cb.send(Err(format!("ExecuteScript error: {e}")));
                } else {
                    let _ = tx_cb.send(Ok(result));
                }
                Ok(())
            }));
            unsafe {
                let pcwstr = windows_core::PCWSTR::from_raw(wide.as_ptr());
                if let Err(e) = core.ExecuteScript(pcwstr, &handler) {
                    let _ = tx.send(Err(format!("ExecuteScript invoke failed: {e}")));
                }
            }
        })
        .map_err(|e| format!("with_webview failed: {e}"))?;

        let raw = rx
            .recv_timeout(Duration::from_millis(timeout_ms.clamp(200, 60_000)))
            .map_err(|_| format!("TIMEOUT: eval exceeded {timeout_ms}ms"))??;
        serde_json::from_str::<serde_json::Value>(&raw).or_else(|_| Ok(serde_json::Value::String(raw)))
    }

    #[cfg(not(windows))]
    pub fn eval_js_with_result(
        &self,
        _app: &AppHandle,
        _tab_id: &str,
        _script: &str,
        _timeout_ms: u64,
    ) -> Result<serde_json::Value, String> {
        Err("eval_js_with_result is currently implemented for Windows WebView2.".into())
    }

    fn instantiate_webview(&self, app: &AppHandle, tab: &BrowserTab, bounds: &TabBounds) -> Result<(), String> {
        let window = app
            .get_window("main")
            .ok_or_else(|| "Main window not found".to_string())?;
        let parsed = validate_http_url(&tab.url)?;
        let (x, y, w, h) = bounds.clamped();
        let tab_id = tab.id.clone();
        let tab_id_nav = tab_id.clone();
        let tab_id_dl = tab_id.clone();
        let tab_id_win = tab_id.clone();
        let state_ref = self.state.clone();
        let app_nav = app.clone();
        let app_dl = app.clone();
        let app_win = app.clone();

        let builder = WebviewBuilder::new(&tab.webview_label, WebviewUrl::External(parsed))
            .data_directory(self.data_dir.clone())
            .initialization_script(super::dom_bundle::injected_dom_js())
            .on_page_load(move |_wv, payload| {
                let loading = matches!(payload.event(), PageLoadEvent::Started);
                let url = payload.url().to_string();
                {
                    let mut st = state_ref.lock().unwrap();
                    if let Some(t) = st.tabs.get_mut(&tab_id_nav) {
                        t.url = url.clone();
                        t.loading = loading;
                        if loading {
                            t.generation += 1;
                        }
                    }
                }
                emit_nav(
                    &app_nav,
                    NavEvent {
                        tab_id: tab_id_nav.clone(),
                        url,
                        loading,
                    },
                );
            })
            .on_new_window(move |url, _features| {
                let host = url.host_str().unwrap_or("").to_ascii_lowercase();
                // Allow OAuth/sign-in popups natively so `window.opener` stays connected
                // and returns the auth token to the parent tab (Google, Apple, GitHub, Microsoft).
                let is_auth_popup = host.ends_with("google.com")
                    || host.ends_with("apple.com")
                    || host.ends_with("microsoftonline.com")
                    || host.ends_with("live.com")
                    || host.ends_with("github.com")
                    || host.ends_with("indeed.com");
                if is_auth_popup {
                    return NewWindowResponse::Allow;
                }
                emit_new_tab_request(
                    &app_win,
                    NewTabRequest {
                        source_tab_id: tab_id_win.clone(),
                        url: url.to_string(),
                    },
                );
                NewWindowResponse::Deny
            })
            .on_download(move |_wv, event| {
                match event {
                    tauri::webview::DownloadEvent::Requested { url, destination: _ } => {
                        emit_download(
                            &app_dl,
                            DownloadEvent {
                                tab_id: tab_id_dl.clone(),
                                url: url.to_string(),
                                path: None,
                                completed: false,
                                success: false,
                            },
                        );
                    }
                    tauri::webview::DownloadEvent::Finished { url, path, success } => {
                        emit_download(
                            &app_dl,
                            DownloadEvent {
                                tab_id: tab_id_dl.clone(),
                                url: url.to_string(),
                                path: path.map(|p| p.to_string_lossy().into_owned()),
                                completed: true,
                                success,
                            },
                        );
                    }
                    _ => {}
                }
                true
            });

        window
            .add_child(builder, LogicalPosition::new(x, y), LogicalSize::new(w, h))
            .map_err(|e| format!("create child webview: {e}"))?;

        let mut st = self.state.lock().unwrap();
        if let Some(t) = st.tabs.get_mut(&tab.id) {
            t.instantiated = true;
        }
        Ok(())
    }
}
