//! Authenticated, correlated Browser RPC Hub on a dedicated random loopback port.
//! Never collides with LLAMA_UPSTREAM (8079) or PROXY_PORT (8080).

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{oneshot, Mutex, Notify};

const TOKEN_HEADER: &str = "x-forge-browser-token";
const MAX_UPLOAD_BYTES: u64 = 25 * 1024 * 1024;
const ALLOWED_EXTENSIONS: &[&str] = &["pdf", "doc", "docx", "txt", "png", "jpg", "jpeg", "csv"];

static SEQ: AtomicU64 = AtomicU64::new(1);

fn make_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let mut h = Sha256::new();
    h.update(format!("forge-browser-rpc:{nanos}:{pid}:{seq}"));
    format!("{:x}", h.finalize())
}

pub fn make_request_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("req_{:012x}_{seq}", (nanos & 0xFFFF_FFFF_FFFF) as u64)
}

pub fn validate_http_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err("Only http:// and https:// URLs are allowed.".into());
    }
    let after_scheme = trimmed.split_once("://").map(|(_, r)| r).unwrap_or("");
    let authority = after_scheme.split('/').next().unwrap_or("");
    if authority.contains('@') {
        return Err("URLs with embedded credentials are not allowed.".into());
    }
    if authority.is_empty() {
        return Err("URL host is missing.".into());
    }
    Ok(trimmed.to_string())
}

pub fn validate_upload_path(raw: &str) -> Result<std::path::PathBuf, String> {
    let p = std::path::PathBuf::from(raw);
    if !p.is_absolute() {
        return Err("Upload path must be absolute.".into());
    }
    let meta = std::fs::metadata(&p).map_err(|e| format!("Cannot read upload file: {e}"))?;
    if !meta.is_file() {
        return Err("Upload path is not a regular file.".into());
    }
    if meta.len() > MAX_UPLOAD_BYTES {
        return Err(format!("Upload exceeds 25 MB limit ({} bytes).", meta.len()));
    }
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !ALLOWED_EXTENSIONS.contains(&ext.as_str()) {
        return Err(format!("Disallowed upload file extension: .{ext}"));
    }
    Ok(p)
}

#[derive(Clone)]
pub struct BrowserRpcHub {
    pub rpc_url: String,
    pub token: String,
    inner: Arc<HubInner>,
}

struct HubInner {
    pending: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    queue: Mutex<VecDeque<Value>>,
    notify: Notify,
    tab_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    host_connected: Mutex<bool>,
}

static GLOBAL_HUB: OnceLock<BrowserRpcHub> = OnceLock::new();

pub fn global_hub() -> Option<&'static BrowserRpcHub> {
    GLOBAL_HUB.get()
}

impl BrowserRpcHub {
    pub async fn start() -> Result<Self, String> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("bind browser rpc hub: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("rpc hub local_addr: {e}"))?;
        let token = make_token();
        let hub = Self {
            rpc_url: format!("http://127.0.0.1:{}", addr.port()),
            token,
            inner: Arc::new(HubInner {
                pending: Mutex::new(HashMap::new()),
                queue: Mutex::new(VecDeque::new()),
                notify: Notify::new(),
                tab_locks: Mutex::new(HashMap::new()),
                host_connected: Mutex::new(false),
            }),
        };

        let plugin = crate::browser_plugin::BrowserPlugin::new(
            hub.rpc_url.clone(),
            hub.token.clone(),
            false,
        );
        let app = Router::new()
            .route("/rpc", post(handle_rpc))
            .route("/host/poll", get(handle_host_poll))
            .route("/host/reply", post(handle_host_reply))
            .route("/health", get(handle_health))
            .with_state(hub.clone())
            .merge(plugin.router());

        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        // Publish ephemeral loopback endpoint + token for the Tauri desktop host.
        if let Some(root) = crate::tools::ws().parent() {
            let meta_dir = root.join("Qwen4_Workspace").join("embedded_browser_profile");
            let _ = std::fs::create_dir_all(&meta_dir);
            let meta = json!({
                "rpc_url": hub.rpc_url,
                "token": hub.token,
                "pid": std::process::id(),
            });
            let _ = std::fs::write(meta_dir.join("forge-rpc.json"), meta.to_string());
        }

        let _ = GLOBAL_HUB.set(hub.clone());
        Ok(hub)
    }

    #[allow(dead_code)]
    pub async fn is_host_connected(&self) -> bool {
        *self.inner.host_connected.lock().await
    }

    fn is_authorized(&self, headers: &HeaderMap) -> bool {
        headers
            .get(TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(|got| got == self.token)
            .unwrap_or(false)
    }

    async fn tab_lock(&self, tab_id: &str) -> Arc<Mutex<()>> {
        let mut locks = self.inner.tab_locks.lock().await;
        locks
            .entry(tab_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    /// Dispatch a correlated RPC call; serializes mutating calls per tab_id
    /// while permitting parallel calls across independent tab_ids.
    pub async fn call(&self, mut req: Value) -> Value {
        let started = Instant::now();
        let req_id = req["request_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(make_request_id);
        req["request_id"] = json!(req_id);

        let method = req["method"].as_str().unwrap_or("").to_string();
        if method.is_empty() {
            return err_resp(&req_id, "INVALID_PARAMS", "Missing RPC method.", started);
        }

        // Security checks before dispatching to host.
        if matches!(method.as_str(), "tabs.open" | "navigation.navigate") {
            let url = req["params"]["url"].as_str().unwrap_or("");
            if let Err(e) = validate_http_url(url) {
                return err_resp(&req_id, "NAVIGATION_BLOCKED", &e, started);
            }
        }
        if method == "files.upload" {
            if req["params"]["approved"] != true {
                return err_resp(&req_id, "UPLOAD_DENIED", "File upload requires explicit approval.", started);
            }
            let path = req["params"]["path"].as_str().unwrap_or("");
            if let Err(e) = validate_upload_path(path) {
                return err_resp(&req_id, "UPLOAD_DENIED", &e, started);
            }
        }

        let timeout_ms = req["timeout_ms"].as_u64().unwrap_or(15_000).clamp(200, 60_000);
        let tab_id = req["tab_id"].as_str().map(str::to_string);

        // Serialize mutating operations on the same tab.
        let is_mutating = !matches!(
            method.as_str(),
            "tabs.list" | "browser.snapshot" | "browser.find" | "browser.get_info" | "browser.get_url"
        );
        let _guard = if is_mutating {
            if let Some(tid) = tab_id.as_deref() {
                let lock = self.tab_lock(tid).await;
                Some(lock.lock_owned().await)
            } else {
                None
            }
        } else {
            None
        };

        let (tx, rx) = oneshot::channel();
        {
            self.inner.pending.lock().await.insert(req_id.clone(), tx);
            self.inner.queue.lock().await.push_back(req);
            self.inner.notify.notify_one();
        }

        match tokio::time::timeout(Duration::from_millis(timeout_ms), rx).await {
            Ok(Ok(mut resp)) => {
                resp["request_id"] = json!(req_id);
                if resp["elapsed_ms"].is_null() {
                    resp["elapsed_ms"] = json!(started.elapsed().as_millis() as u64);
                }
                resp
            }
            Ok(Err(_)) => err_resp(&req_id, "CANCELLED", "RPC channel closed.", started),
            Err(_) => {
                self.inner.pending.lock().await.remove(&req_id);
                err_resp(&req_id, "TIMEOUT", &format!("RPC timed out after {timeout_ms}ms."), started)
            }
        }
    }

    pub async fn reply(&self, resp: Value) -> bool {
        let Some(req_id) = resp["request_id"].as_str() else {
            return false;
        };
        if let Some(tx) = self.inner.pending.lock().await.remove(req_id) {
            tx.send(resp).is_ok()
        } else {
            false
        }
    }
}

fn err_resp(req_id: &str, code: &str, message: &str, started: Instant) -> Value {
    json!({
        "request_id": req_id,
        "ok": false,
        "error": { "code": code, "message": message },
        "elapsed_ms": started.elapsed().as_millis() as u64
    })
}

async fn handle_health() -> Response {
    Json(json!({ "ok": true, "service": "forge-browser-rpc" })).into_response()
}

async fn handle_rpc(
    State(hub): State<BrowserRpcHub>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    if !hub.is_authorized(&headers) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "ok": false,
                "error": { "code": "UNAUTHORIZED", "message": "Invalid browser RPC token." }
            })),
        )
            .into_response();
    }
    Json(hub.call(req).await).into_response()
}

async fn handle_host_poll(State(hub): State<BrowserRpcHub>, headers: HeaderMap) -> Response {
    if !hub.is_authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    *hub.inner.host_connected.lock().await = true;

    let notified = hub.inner.notify.notified();
    if let Some(req) = hub.inner.queue.lock().await.pop_front() {
        return Json(json!({ "request": req })).into_response();
    }
    let _ = tokio::time::timeout(Duration::from_secs(15), notified).await;
    let req = hub.inner.queue.lock().await.pop_front();
    Json(json!({ "request": req })).into_response()
}

async fn handle_host_reply(
    State(hub): State<BrowserRpcHub>,
    headers: HeaderMap,
    Json(resp): Json<Value>,
) -> Response {
    if !hub.is_authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let delivered = hub.reply(resp).await;
    Json(json!({ "delivered": delivered })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation_blocks_dangerous_schemes() {
        assert!(validate_http_url("https://in.indeed.com/").is_ok());
        assert!(validate_http_url("http://127.0.0.1:8080/").is_ok());
        assert!(validate_http_url("javascript:alert(1)").is_err());
        assert!(validate_http_url("file:///C:/Windows/System32").is_err());
        assert!(validate_http_url("data:text/html,hi").is_err());
        assert!(validate_http_url("https://user:pass@example.com").is_err());
    }

    #[tokio::test]
    async fn rpc_auth_rejects_missing_token() {
        let hub = BrowserRpcHub::start().await.unwrap();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let res = client
            .post(format!("{}/rpc", hub.rpc_url))
            .json(&json!({ "method": "tabs.list", "params": {} }))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn rpc_correlates_concurrent_requests() {
        let hub = BrowserRpcHub::start().await.unwrap();
        let h1 = hub.clone();
        let h2 = hub.clone();

        let call1 = tokio::spawn(async move {
            h1.call(json!({ "request_id": "req_a", "tab_id": "tab_1", "method": "browser.get_url", "timeout_ms": 2000 })).await
        });
        let call2 = tokio::spawn(async move {
            h2.call(json!({ "request_id": "req_b", "tab_id": "tab_2", "method": "browser.get_url", "timeout_ms": 2000 })).await
        });

        tokio::time::sleep(Duration::from_millis(40)).await;
        // Reply in reverse order to prove correlation by request_id.
        assert!(hub.reply(json!({ "request_id": "req_b", "ok": true, "result": { "url": "https://b.test" } })).await);
        assert!(hub.reply(json!({ "request_id": "req_a", "ok": true, "result": { "url": "https://a.test" } })).await);

        let r1 = call1.await.unwrap();
        let r2 = call2.await.unwrap();
        assert_eq!(r1["request_id"], "req_a");
        assert_eq!(r1["result"]["url"], "https://a.test");
        assert_eq!(r2["request_id"], "req_b");
        assert_eq!(r2["result"]["url"], "https://b.test");
    }

    #[tokio::test]
    async fn rpc_timeout_returns_timeout_error() {
        let hub = BrowserRpcHub::start().await.unwrap();
        let resp = hub
            .call(json!({ "request_id": "req_timeout", "tab_id": "tab_1", "method": "browser.snapshot", "timeout_ms": 250 }))
            .await;
        assert_eq!(resp["ok"], false);
        assert_eq!(resp["error"]["code"], "TIMEOUT");
    }
}
