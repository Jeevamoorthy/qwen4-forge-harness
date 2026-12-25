//! Multi-session desktop attachment lifecycle (protocol version 4).
//!
//! Uses `serde_json::Value` directly so root `Cargo.toml` needs zero new dependencies.

use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use tokio::sync::{oneshot, Notify};

pub const PROTOCOL_VERSION: u32 = 4;

#[derive(Clone, Debug)]
pub struct BrowserTabState {
    pub id: String,
    pub url: String,
    pub title: String,
    pub active: bool,
    pub loading: bool,
    pub generation: u64,
}

impl BrowserTabState {
    pub fn from_json(v: &Value) -> Option<Self> {
        let id = v["id"].as_str()?.to_string();
        let url = v["url"].as_str().unwrap_or("").to_string();
        Some(Self {
            id,
            url,
            title: v["title"].as_str().unwrap_or("").to_string(),
            active: v["active"].as_bool().unwrap_or(false),
            loading: v["loading"].as_bool().unwrap_or(false),
            generation: v["generation"].as_u64().unwrap_or(0),
        })
    }
}

pub struct PendingCommand {
    pub connection_id: String,
    pub session_id: String,
    pub tab_id: String,
    pub method: String,
    pub params: Value,
    pub deadline_ms: u64,
    pub requires_state_ack: bool,
    pub tx: Option<oneshot::Sender<Value>>,
    pub result_buffer: Option<Value>,
    pub state_version_at_start: u64,
}

pub struct SessionAttachment {
    pub session_id: String,
    pub connection_id: String,
    pub state_version: u64,
    pub ready: bool,
    pub tabs: Vec<BrowserTabState>,
    pub control_queue: VecDeque<Value>,
    pub pending: HashMap<String, PendingCommand>,
    pub notify: Arc<Notify>,
}

impl SessionAttachment {
    pub fn new(session_id: String, connection_id: String) -> Self {
        let mut control_queue = VecDeque::new();
        control_queue.push_back(json!({
            "type": "attached",
            "connectionID": connection_id,
            "sessionID": session_id,
            "version": PROTOCOL_VERSION,
        }));
        Self {
            session_id,
            connection_id,
            state_version: 0,
            ready: true,
            tabs: Vec::new(),
            control_queue,
            pending: HashMap::new(),
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn fail_all_pending(&mut self, code: &str, message: &str) {
        for (req_id, mut cmd) in self.pending.drain() {
            if let Some(tx) = cmd.tx.take() {
                let _ = tx.send(json!({
                    "requestID": req_id,
                    "connectionID": self.connection_id,
                    "tabID": cmd.tab_id,
                    "ok": false,
                    "error": { "code": code, "message": message }
                }));
            }
        }
    }
}

#[derive(Default)]
pub struct AttachmentRegistry {
    pub sessions: HashMap<String, SessionAttachment>,
    /// Replaced/detached connection IDs so displaced hosts can never reclaim ownership.
    pub retired_connections: HashMap<String, String>,
}

impl AttachmentRegistry {
    pub fn attach(
        &mut self,
        version: u32,
        session_id: String,
        connection_id: String,
    ) -> Result<(bool, String), (&'static str, String)> {
        if version != PROTOCOL_VERSION {
            return Err((
                "VERSION_MISMATCH",
                format!("Expected protocol version {PROTOCOL_VERSION}, got {version}."),
            ));
        }
        if session_id.is_empty() || connection_id.is_empty() {
            return Err(("INVALID_PARAMS", "sessionID and connectionID are required.".into()));
        }
        if self.retired_connections.contains_key(&connection_id) {
            return Err((
                "REPLACED",
                "This connectionID was already replaced and cannot reclaim ownership.".into(),
            ));
        }

        let mut replaced_old = false;
        if let Some(prev) = self.sessions.get_mut(&session_id) {
            if prev.connection_id != connection_id {
                let old_conn = prev.connection_id.clone();
                prev.fail_all_pending("REPLACED", "Desktop attachment was replaced by a newer host.");
                self.retired_connections.insert(old_conn, session_id.clone());
                replaced_old = true;
            } else {
                return Ok((false, connection_id));
            }
        }

        let next = SessionAttachment::new(session_id.clone(), connection_id.clone());
        next.notify.notify_waiters();
        self.sessions.insert(session_id, next);
        Ok((replaced_old, connection_id))
    }

    pub fn update_state(
        &mut self,
        session_id: &str,
        connection_id: &str,
        version: u64,
        tabs: Vec<BrowserTabState>,
    ) -> Result<u64, (&'static str, String)> {
        let att = self
            .sessions
            .get_mut(session_id)
            .ok_or(("DETACHED", "Session has no active desktop attachment.".into()))?;
        if att.connection_id != connection_id {
            return Err(("REPLACED", "connectionID is not the active owner for this session.".into()));
        }
        if version < att.state_version {
            return Err((
                "STALE_STATE",
                format!("Rejected older state version {version} (current {}).", att.state_version),
            ));
        }
        if version > att.state_version {
            att.state_version = version;
            att.tabs = tabs;
            let ready_ids: Vec<String> = att
                .pending
                .iter()
                .filter(|(_, p)| p.requires_state_ack && p.result_buffer.is_some())
                .map(|(k, _)| k.clone())
                .collect();
            for id in ready_ids {
                if let Some(mut p) = att.pending.remove(&id) {
                    if let (Some(tx), Some(res)) = (p.tx.take(), p.result_buffer.take()) {
                        let _ = tx.send(res);
                    }
                }
            }
        }
        Ok(att.state_version)
    }

    pub fn detach(&mut self, session_id: &str, connection_id: &str) -> bool {
        let matches = self
            .sessions
            .get(session_id)
            .map(|a| a.connection_id == connection_id)
            .unwrap_or(false);
        if !matches {
            return false;
        }
        if let Some(mut att) = self.sessions.remove(session_id) {
            att.fail_all_pending("DETACHED", "Desktop host detached.");
            att.notify.notify_waiters();
            self.retired_connections.insert(connection_id.to_string(), session_id.to_string());
        }
        true
    }
}
