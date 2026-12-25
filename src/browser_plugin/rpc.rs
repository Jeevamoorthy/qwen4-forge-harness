//! Typed two-step RPC transport & HTTP router for the browser plugin.
//! Uses `serde_json::Value` directly so root `Cargo.toml` needs zero new dependencies.

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{oneshot, Mutex};

use super::connection::{AttachmentRegistry, BrowserTabState, PendingCommand, PROTOCOL_VERSION};
use super::operations::{lookup, search};
use super::permissions::{check_operation, PermissionDecision};

const TOKEN_HEADER: &str = "x-forge-browser-token";
const MAX_COMMAND_PAYLOAD_BYTES: usize = 512 * 1024;

#[derive(Clone)]
pub struct BrowserPlugin {
    #[allow(dead_code)]
    pub url: String,
    pub token: String,
    inner: Arc<PluginInner>,
}

struct PluginInner {
    registry: Mutex<AttachmentRegistry>,
    tab_locks: Mutex<HashMap<(String, String), Arc<Mutex<()>>>>,
    allow_evaluate: bool,
}

impl BrowserPlugin {
    pub fn new(url: String, token: String, allow_evaluate: bool) -> Self {
        Self {
            url,
            token,
            inner: Arc::new(PluginInner {
                registry: Mutex::new(AttachmentRegistry::default()),
                tab_locks: Mutex::new(HashMap::new()),
                allow_evaluate,
            }),
        }
    }

    pub fn router(&self) -> Router {
        Router::new()
            .route("/plugin/attach", post(handle_attach))
            .route("/plugin/detach", post(handle_detach))
            .route("/plugin/state", post(handle_state))
            .route("/plugin/control", get(handle_control_poll))
            .route("/plugin/command/{request_id}", get(handle_command_fetch))
            .route("/plugin/result", post(handle_result))
            .route("/plugin/cancel", post(handle_cancel))
            .route("/plugin/search", get(handle_search))
            .with_state(self.clone())
    }

    fn is_authorized(&self, headers: &HeaderMap) -> bool {
        headers
            .get(TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(|got| got == self.token)
            .unwrap_or(false)
    }

    async fn tab_lock(&self, session_id: &str, tab_id: &str) -> Arc<Mutex<()>> {
        let mut locks = self.inner.tab_locks.lock().await;
        locks
            .entry((session_id.to_string(), tab_id.to_string()))
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    #[allow(dead_code)]
    pub async fn execute_command(
        &self,
        session_id: &str,
        request_id: &str,
        tab_id: &str,
        method: &str,
        params: Value,
        timeout_ms: u64,
    ) -> Value {
        let started = Instant::now();
        let err_json = |code: &str, msg: &str| {
            json!({
                "requestID": request_id,
                "tabID": tab_id,
                "ok": false,
                "error": { "code": code, "message": msg },
                "elapsed_ms": started.elapsed().as_millis() as u64
            })
        };

        if params.to_string().len() > MAX_COMMAND_PAYLOAD_BYTES {
            return err_json("OUTPUT_LIMIT", "Command payload exceeds 512 KB limit.");
        }

        if let PermissionDecision::Deny { code, message } =
            check_operation(method, &params, self.inner.allow_evaluate)
        {
            return err_json(code, &message);
        }

        let is_mutating = lookup(method).map(|s| s.mutating).unwrap_or(true);
        let requires_state_ack = matches!(method, "tabs.open" | "tabs.close");

        let _guard = if is_mutating && !tab_id.is_empty() {
            let lock = self.tab_lock(session_id, tab_id).await;
            Some(lock.lock_owned().await)
        } else {
            None
        };

        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let deadline_ms = now_ms + timeout_ms.clamp(200, 60_000);

        let (tx, rx) = oneshot::channel();
        let notify = {
            let mut reg = self.inner.registry.lock().await;
            let Some(att) = reg.sessions.get_mut(session_id) else {
                return err_json("DETACHED", "Session has no active desktop attachment.");
            };
            if !att.ready {
                return err_json("NOT_READY", "Desktop attachment has not completed handshake.");
            }
            let conn_id = att.connection_id.clone();
            let state_version = att.state_version;
            att.pending.insert(
                request_id.to_string(),
                PendingCommand {
                    connection_id: conn_id.clone(),
                    session_id: session_id.to_string(),
                    tab_id: tab_id.to_string(),
                    method: method.to_string(),
                    params,
                    deadline_ms,
                    requires_state_ack,
                    tx: Some(tx),
                    result_buffer: None,
                    state_version_at_start: state_version,
                },
            );
            // Control event intentionally omits full script/params/file bytes.
            att.control_queue.push_back(json!({
                "type": "command",
                "requestID": request_id,
                "connectionID": conn_id,
                "tabID": tab_id,
                "method": method,
            }));
            att.notify.clone()
        };
        notify.notify_waiters();

        match tokio::time::timeout(Duration::from_millis(timeout_ms.clamp(200, 60_000)), rx).await {
            Ok(Ok(v)) => v,
            Ok(Err(_)) => err_json("CANCELLED", "Command channel closed."),
            Err(_) => {
                let mut reg = self.inner.registry.lock().await;
                if let Some(att) = reg.sessions.get_mut(session_id) {
                    att.pending.remove(request_id);
                }
                err_json("TIMEOUT", &format!("Command timed out after {timeout_ms}ms."))
            }
        }
    }
}

async fn handle_attach(
    State(plugin): State<BrowserPlugin>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    if !plugin.is_authorized(&headers) {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "ok": false, "error": { "code": "UNAUTHORIZED" } }))).into_response();
    }
    let version = req["version"].as_u64().unwrap_or(0) as u32;
    let session_id = req["sessionID"].as_str().unwrap_or("").to_string();
    let connection_id = req["connectionID"].as_str().unwrap_or("").to_string();

    let mut reg = plugin.inner.registry.lock().await;
    match reg.attach(version, session_id.clone(), connection_id) {
        Ok((replaced, conn_id)) => Json(json!({
            "ok": true,
            "version": PROTOCOL_VERSION,
            "sessionID": session_id,
            "connectionID": conn_id,
            "replaced": replaced
        }))
        .into_response(),
        Err((code, msg)) => (
            StatusCode::CONFLICT,
            Json(json!({ "ok": false, "error": { "code": code, "message": msg } })),
        )
            .into_response(),
    }
}

async fn handle_detach(
    State(plugin): State<BrowserPlugin>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    if !plugin.is_authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let session_id = req["sessionID"].as_str().unwrap_or("");
    let connection_id = req["connectionID"].as_str().unwrap_or("");
    let mut reg = plugin.inner.registry.lock().await;
    let detached = reg.detach(session_id, connection_id);
    Json(json!({ "ok": true, "detached": detached })).into_response()
}

async fn handle_state(
    State(plugin): State<BrowserPlugin>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    if !plugin.is_authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let session_id = req["sessionID"].as_str().unwrap_or("");
    let connection_id = req["connectionID"].as_str().unwrap_or("");
    let version = req["version"].as_u64().unwrap_or(0);
    let tabs: Vec<BrowserTabState> = req["tabs"]
        .as_array()
        .map(|arr| arr.iter().filter_map(BrowserTabState::from_json).collect())
        .unwrap_or_default();

    let mut reg = plugin.inner.registry.lock().await;
    match reg.update_state(session_id, connection_id, version, tabs) {
        Ok(ver) => Json(json!({ "ok": true, "ack": true, "version": ver })).into_response(),
        Err((code, msg)) => (
            StatusCode::CONFLICT,
            Json(json!({ "ok": false, "error": { "code": code, "message": msg } })),
        )
            .into_response(),
    }
}

async fn handle_control_poll(
    State(plugin): State<BrowserPlugin>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !plugin.is_authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let session_id = q.get("sessionID").map(String::as_str).unwrap_or("");
    let connection_id = q.get("connectionID").map(String::as_str).unwrap_or("");

    let notify = {
        let mut reg = plugin.inner.registry.lock().await;
        let Some(att) = reg.sessions.get_mut(session_id) else {
            return (StatusCode::GONE, Json(json!({ "ok": false, "error": { "code": "DETACHED" } }))).into_response();
        };
        if att.connection_id != connection_id {
            return (StatusCode::CONFLICT, Json(json!({ "ok": false, "error": { "code": "REPLACED" } }))).into_response();
        }
        if let Some(ev) = att.control_queue.pop_front() {
            return Json(json!({ "ok": true, "event": ev })).into_response();
        }
        att.notify.clone()
    };

    let _ = tokio::time::timeout(Duration::from_secs(15), notify.notified()).await;
    let mut reg = plugin.inner.registry.lock().await;
    let ev = reg
        .sessions
        .get_mut(session_id)
        .filter(|a| a.connection_id == connection_id)
        .and_then(|a| a.control_queue.pop_front());
    Json(json!({ "ok": true, "event": ev })).into_response()
}

async fn handle_command_fetch(
    State(plugin): State<BrowserPlugin>,
    headers: HeaderMap,
    Path(request_id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !plugin.is_authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let session_id = q.get("sessionID").map(String::as_str).unwrap_or("");
    let connection_id = q.get("connectionID").map(String::as_str).unwrap_or("");

    let reg = plugin.inner.registry.lock().await;
    let Some(att) = reg.sessions.get(session_id) else {
        return (StatusCode::GONE, Json(json!({ "ok": false, "error": { "code": "DETACHED" } }))).into_response();
    };
    if att.connection_id != connection_id {
        return (StatusCode::FORBIDDEN, Json(json!({ "ok": false, "error": { "code": "REPLACED" } }))).into_response();
    }
    let Some(cmd) = att.pending.get(&request_id) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "ok": false, "error": { "code": "NOT_FOUND" } }))).into_response();
    };
    if cmd.connection_id != connection_id {
        return (StatusCode::FORBIDDEN, Json(json!({ "ok": false, "error": { "code": "FORBIDDEN" } }))).into_response();
    }
    Json(json!({
        "requestID": request_id,
        "connectionID": cmd.connection_id,
        "sessionID": cmd.session_id,
        "tabID": cmd.tab_id,
        "method": cmd.method,
        "params": cmd.params,
        "deadline": cmd.deadline_ms
    }))
    .into_response()
}

async fn handle_result(
    State(plugin): State<BrowserPlugin>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    if !plugin.is_authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let session_id = req["sessionID"].as_str().unwrap_or("");
    let connection_id = req["connectionID"].as_str().unwrap_or("");
    let request_id = req["requestID"].as_str().unwrap_or("");
    let tab_id = req["tabID"].as_str().unwrap_or("");
    let ok = req["ok"].as_bool().unwrap_or(false);

    let mut reg = plugin.inner.registry.lock().await;
    let Some(att) = reg.sessions.get_mut(session_id) else {
        return Json(json!({ "delivered": false, "code": "DETACHED" })).into_response();
    };
    if att.connection_id != connection_id {
        return (StatusCode::FORBIDDEN, Json(json!({ "delivered": false, "code": "REPLACED" }))).into_response();
    }

    let payload = json!({
        "requestID": request_id,
        "connectionID": connection_id,
        "tabID": tab_id,
        "ok": ok,
        "result": req.get("result").cloned(),
        "error": req.get("error").cloned(),
    });

    if let Some(pending) = att.pending.get_mut(request_id) {
        if ok && pending.requires_state_ack && att.state_version <= pending.state_version_at_start {
            pending.result_buffer = Some(payload);
            return Json(json!({ "delivered": true, "awaiting_state_ack": true })).into_response();
        }
    }

    if let Some(mut pending) = att.pending.remove(request_id) {
        if let Some(tx) = pending.tx.take() {
            let _ = tx.send(payload);
            return Json(json!({ "delivered": true })).into_response();
        }
    }
    Json(json!({ "delivered": false })).into_response()
}

async fn handle_cancel(
    State(plugin): State<BrowserPlugin>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    if !plugin.is_authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let session_id = req["sessionID"].as_str().unwrap_or("");
    let request_id = req["requestID"].as_str().unwrap_or("");

    let mut reg = plugin.inner.registry.lock().await;
    if let Some(att) = reg.sessions.get_mut(session_id) {
        let conn_id = att.connection_id.clone();
        if let Some(mut p) = att.pending.remove(request_id) {
            if let Some(tx) = p.tx.take() {
                let _ = tx.send(json!({
                    "requestID": request_id,
                    "connectionID": conn_id,
                    "tabID": p.tab_id,
                    "ok": false,
                    "error": { "code": "CANCELLED", "message": "Request cancelled." }
                }));
            }
            att.control_queue.push_back(json!({
                "type": "cancel",
                "requestID": request_id,
                "connectionID": conn_id,
            }));
            att.notify.notify_waiters();
            return Json(json!({ "cancelled": true })).into_response();
        }
    }
    Json(json!({ "cancelled": false })).into_response()
}

async fn handle_search(
    State(plugin): State<BrowserPlugin>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !plugin.is_authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    Json(search(
        q.get("namespace").map(String::as_str),
        q.get("query").map(String::as_str),
    ))
    .into_response()
}
