//! Desktop HTTP/SSE API routes shared by Tauri v2 and the :8080 web fallback.

use crate::{
    agent::{self, ApprovalDecision, RunRequest},
    proxy::App,
    snapshots, tools,
};
use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use rusqlite::params;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::sync::mpsc;

type S = State<Arc<App>>;

pub async fn ui_session_get(State(app): S) -> Response {
    let db = app.db.lock().unwrap();
    let id: Option<String> = db.query_row(
        "SELECT s.id FROM ui_state u JOIN sessions s ON s.id=u.value WHERE u.key='session'",
        [], |r| r.get(0)).ok();
    Json(json!({"session_id": id})).into_response()
}

pub async fn ui_session_set(State(app): S, Json(p): Json<Value>) -> Response {
    let id = p["session_id"].as_str().unwrap_or("");
    let db = app.db.lock().unwrap();
    let exists: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [id], |r| r.get(0)).unwrap_or(false);
    if !exists { return bad(StatusCode::NOT_FOUND, "Session not found"); }
    match db.execute("INSERT OR REPLACE INTO ui_state(key,value) VALUES ('session',?1)", [id]) {
        Ok(_) => Json(json!({"ok": true})).into_response(),
        Err(e) => bad(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn bad(status: StatusCode, msg: impl std::fmt::Display) -> Response {
    (status, Json(json!({"error": msg.to_string()}))).into_response()
}

pub fn open_browser_url(raw: &str) -> Result<(), String> {
    let url = reqwest::Url::parse(raw).map_err(|e| e.to_string())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none()
        || !url.username().is_empty() || url.password().is_some() {
        return Err("Only HTTP(S) URLs without credentials can be opened.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer.exe").arg(url.as_str())
            .creation_flags(0x08000000).spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(windows))]
    { Err("Opening the system browser is available on Windows.".into()) }
}

pub async fn browser_open(Json(p): Json<Value>) -> Response {
    match open_browser_url(p["url"].as_str().unwrap_or("")) {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(e) => bad(StatusCode::BAD_REQUEST, e),
    }
}

pub async fn browser_visit(State(app): S, Json(p): Json<Value>) -> Response {
    let Some(url) = agent::requested_live_site(p["prompt"].as_str().unwrap_or("")) else {
        return bad(StatusCode::BAD_REQUEST, "No supported website found in this request.");
    };
    match tools::call_tool("browser_open", &json!({"url": url, "approved": true})).await {
        Ok(_) => {
            if let Some(sid) = p["session_id"].as_str() {
                app.agent.notify(sid, "web_preview", json!({"url": url}));
            }
            Json(json!({"ok": true, "url": url})).into_response()
        },
        Err(e) => bad(StatusCode::BAD_GATEWAY, e),
    }
}

pub async fn browser_pane(Json(p): Json<Value>) -> Response {
    let action = p["action"].as_str().unwrap_or("");
    if !matches!(action, "open" | "frame" | "resize" | "point" | "move" | "drag" | "type" | "key" | "scroll" | "back" | "forward" | "reload" | "close") {
        return bad(StatusCode::BAD_REQUEST, "Unsupported browser action.");
    }
    if p["text"].as_str().is_some_and(|s| s.len() > 10000) {
        return bad(StatusCode::BAD_REQUEST, "Text is too long.");
    }
    match tools::browser_pane(p, true).await {
        Ok(value) => ([(header::CACHE_CONTROL, "no-store")], Json(value)).into_response(),
        Err(e) => bad(StatusCode::BAD_GATEWAY, e),
    }
}

pub async fn document_extract(Json(p): Json<Value>) -> Response {
    use base64::Engine;
    let Some(data) = p["data"].as_str() else {
        return bad(StatusCode::BAD_REQUEST, "Missing PDF data.");
    };
    if data.len() > 27_000_000 { return bad(StatusCode::BAD_REQUEST, "PDF exceeds 20 MB."); }
    let encoded = data.split_once(',').map(|(_, b)| b).unwrap_or(data);
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded) else {
        return bad(StatusCode::BAD_REQUEST, "Invalid PDF encoding.");
    };
    match tokio::task::spawn_blocking(move || tools::pdf_text(&bytes)).await {
        Ok(Ok(text)) => Json(json!({"text": text})).into_response(),
        Ok(Err(e)) => bad(StatusCode::BAD_REQUEST, e),
        Err(_) => bad(StatusCode::INTERNAL_SERVER_ERROR, "PDF extraction failed."),
    }
}

fn valid_image(data: &str) -> bool {
    use base64::Engine;
    let Some((header, encoded)) = data.split_once(',') else { return false };
    if encoded.len() > 7_000_000 { return false; }
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded) else { return false };
    if bytes.len() > 5_000_000 { return false; }
    match header {
        "data:image/png;base64" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "data:image/jpeg;base64" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "data:image/webp;base64" => bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
        _ => false,
    }
}

pub async fn agent_run(State(app): S, Json(p): Json<Value>) -> Response {
    let session_id = p["session_id"].as_str().unwrap_or("default").to_string();
    let prompt = p["prompt"].as_str().unwrap_or("").trim().to_string();
    let images: Vec<String> = p["images"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default();
    if images.len() > 4 || images.iter().any(|s| !valid_image(s)) {
        return bad(StatusCode::BAD_REQUEST, "Attach up to four PNG, JPEG or WebP images, each at most 5 MB.");
    }
    let prompt = if prompt.is_empty() && !images.is_empty() { "Describe the attached image.".to_string() } else { prompt };
    if prompt.is_empty() {
        return bad(StatusCode::BAD_REQUEST, "empty prompt");
    }
    let replay_message_id = p["replay_message_id"].as_i64();
    if let Some(id) = replay_message_id {
        let db = app.db.lock().unwrap();
        let content: Option<String> = db.query_row(
            "SELECT content FROM messages WHERE session_id=?1 AND id=?2 AND role='user'",
            params![session_id, id], |r| r.get(0)
        ).ok();
        if content.as_deref().map(str::trim) != Some(prompt.as_str()) {
            return bad(StatusCode::BAD_REQUEST, "Reload requires a saved user message");
        }
    }
    if let Some(actual) = live_model(&app).await {
        let selected = read_active_model();
        if !same_model(&actual, &selected) {
            return bad(StatusCode::CONFLICT, format!("Server is running {actual}; selected model is {selected}. Switch models before sending."));
        }
    }
    let mode = tools::PermissionMode::parse(p["mode"].as_str().unwrap_or("auto_edit"));
    let tools_enabled = p["tools_enabled"].as_bool().unwrap_or(true);
    let web_search_enabled = true;
    let max_tokens = p["max_tokens"].as_u64().unwrap_or(8192) as u32;

    let Some(cancel) = app.agent.reserve(&session_id) else {
        return bad(StatusCode::CONFLICT, "This chat already has a running turn. Stop it before sending again.");
    };

    let hub = app.agent.clone();
    let db = app.db.clone();
    let http = app.http.clone();
    let upstream = app.upstream.clone();
    let qee = app.qee.clone();
    let sid = session_id.clone();

    tokio::spawn(async move {
        agent::run_turn(
            hub,
            db,
            http,
            upstream,
            qee,
            RunRequest { replay_message_id, session_id: sid, prompt, images, mode, tools_enabled, web_search_enabled, max_tokens },
            cancel,
        )
        .await;
    });
    Json(json!({"ok": true, "session_id": session_id})).into_response()
}

pub async fn agent_stream(State(app): S, Query(q): Query<HashMap<String, String>>) -> Response {
    let sid = q.get("session_id").cloned().unwrap_or_else(|| "default".into());
    let (replay, mut rx) = app.agent.subscribe(&sid);
    let (tx, out_rx) = mpsc::channel::<Result<String, std::io::Error>>(128);

    tokio::spawn(async move {
        let _ = tx.send(Ok(": connected\n\n".into())).await;
        for msg in replay {
            if tx.send(Ok(format!("data: {msg}\n\n"))).await.is_err() { return; }
        }
        loop {
            match tokio::time::timeout(Duration::from_secs(15), rx.recv()).await {
                Ok(Ok(msg)) => {
                    if tx.send(Ok(format!("data: {msg}\n\n"))).await.is_err() {
                        break;
                    }
                }
                Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
                Ok(Err(_)) => break,
                Err(_) => {
                    if tx.send(Ok(": ping\n\n".into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    struct RxStream(mpsc::Receiver<Result<String, std::io::Error>>);
    impl futures_core::Stream for RxStream {
        type Item = Result<String, std::io::Error>;
        fn poll_next(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Option<Self::Item>> {
            self.0.poll_recv(cx)
        }
    }

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::CONNECTION, "keep-alive")
        .body(Body::from_stream(RxStream(out_rx)))
        .unwrap()
}

pub async fn agent_approve(State(app): S, Json(p): Json<Value>) -> Response {
    let id = p["approval_id"].as_str().unwrap_or("");
    let dec = ApprovalDecision::parse(p["decision"].as_str().unwrap_or("deny"));
    let ok = app.agent.approve(id, dec);
    Json(json!({"ok": ok})).into_response()
}

pub async fn agent_cancel(State(app): S, Json(p): Json<Value>) -> Response {
    let sid = p["session_id"].as_str().unwrap_or("default");
    app.agent.cancel(sid);
    Json(json!({"ok": true})).into_response()
}

pub async fn list_sessions(State(app): S) -> Response {
    let db = app.db.lock().unwrap();
    let list: Vec<Value> = db
        .prepare(
            "SELECT s.id, s.created_at, s.title,
                    (SELECT m.content FROM messages m WHERE m.session_id = s.id AND m.role = 'user' ORDER BY m.id ASC LIMIT 1)
             FROM sessions s ORDER BY s.created_at DESC LIMIT 50",
        )
        .and_then(|mut s| {
            let rows = s.query_map([], |r| {
                let id: String = r.get(0)?;
                let created_at: f64 = r.get(1)?;
                let raw_title: Option<String> = r.get(2)?;
                let first_user: Option<String> = r.get(3)?;
                let title = clean_session_title(raw_title.as_deref(), first_user.as_deref());
                Ok(json!({ "id": id, "created_at": created_at, "title": title }))
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();
    Json(json!({"sessions": list})).into_response()
}

fn clean_session_title(raw_title: Option<&str>, first_user: Option<&str>) -> String {
    let t = raw_title.unwrap_or("").trim();
    if !t.is_empty() && !t.eq_ignore_ascii_case("session") && !t.eq_ignore_ascii_case("new session") && !t.eq_ignore_ascii_case("untitled") {
        return t.chars().take(52).collect();
    }
    let u = first_user.unwrap_or("").trim();
    if u.is_empty() {
        return "Untitled chat".into();
    }
    let first_line = u
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("---"))
        .unwrap_or(u);
    let cleaned: String = first_line.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.len() > 52 {
        format!("{}...", cleaned.chars().take(49).collect::<String>())
    } else {
        cleaned
    }
}

pub async fn create_session(State(app): S, Json(p): Json<Value>) -> Response {
    let id = p["id"].as_str().map(str::to_string).unwrap_or_else(|| agent::make_id("ses"));
    let title = p["title"].as_str().unwrap_or("New session");
    let _ = app.db.lock().unwrap().execute(
        "INSERT OR IGNORE INTO sessions (id, created_at, title) VALUES (?1, ?2, ?3)",
        params![id, agent::now(), title],
    );
    Json(json!({"id": id, "title": title})).into_response()
}

pub async fn get_session(State(app): S, Path(id): Path<String>) -> Response {
    let db = app.db.lock().unwrap();
    let messages: Vec<Value> = db
        .prepare("SELECT id, role, content, tool_calls_json, tool_call_id, created_at FROM messages WHERE session_id=?1 ORDER BY id ASC")
        .and_then(|mut s| {
            let rows = s.query_map(params![id], |r| {
                let mid: i64 = r.get(0)?;
                let role: String = r.get(1)?;
                let raw_content: String = r.get::<_, Option<String>>(2)?.unwrap_or_default();
                let (content, extracted_steps) = if role == "assistant" && raw_content.contains("<think>") {
                    let mut p = crate::thinking::ThinkingParser::new();
                    let mut out = String::new();
                    for ev in p.push_content(&raw_content).into_iter().chain(p.finish()) {
                        if let crate::thinking::ThinkEvent::ContentDelta { delta } = ev {
                            out.push_str(&delta);
                        }
                    }
                    let clean = out.trim().to_string();
                    let steps = p.steps_json();
                    (clean, steps)
                } else {
                    (raw_content, json!([]))
                };
                Ok(json!({
                    "id": mid,
                    "role": role,
                    "content": content,
                    "extracted_steps": extracted_steps,
                    "tool_calls_json": r.get::<_, Option<String>>(3)?,
                    "tool_call_id": r.get::<_, Option<String>>(4)?,
                    "created_at": r.get::<_, f64>(5)?,
                }))
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    let steps: Vec<Value> = db
        .prepare("SELECT turn_id, step_index, kind, title, raw_content, status FROM thinking_steps WHERE session_id=?1 ORDER BY id ASC")
        .and_then(|mut s| {
            let rows = s.query_map(params![id], |r| {
                Ok(json!({
                    "turn_id": r.get::<_, String>(0)?,
                    "index": r.get::<_, i64>(1)?,
                    "kind": r.get::<_, String>(2)?,
                    "title": r.get::<_, String>(3)?,
                    "raw": r.get::<_, String>(4)?,
                    "status": r.get::<_, String>(5)?,
                }))
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    let artifacts: Vec<Value> = db
        .prepare("SELECT id, turn_id, title, kind, path, created_at FROM artifacts WHERE session_id=?1 ORDER BY created_at DESC")
        .and_then(|mut s| {
            let rows = s.query_map(params![id], |r| {
                Ok(json!({
                    "id": r.get::<_, String>(0)?,
                    "turn_id": r.get::<_, String>(1)?,
                    "title": r.get::<_, String>(2)?,
                    "kind": r.get::<_, String>(3)?,
                    "path": r.get::<_, Option<String>>(4)?,
                    "created_at": r.get::<_, f64>(5)?,
                }))
            })?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    let mut messages = messages;
    for m in &mut messages {
        if let Some(mid) = m["id"].as_i64() {
            let images: Option<String> = db.query_row("SELECT images_json FROM message_images WHERE message_id=?1 AND session_id=?2",
                params![mid, id], |r| r.get(0)).ok();
            if let Some(images) = images.and_then(|s| serde_json::from_str::<Value>(&s).ok()) { m["images"] = images; }
        }
    }
    Json(json!({"id": id, "messages": messages, "steps": steps, "artifacts": artifacts})).into_response()
}

pub async fn delete_session(State(app): S, Path(id): Path<String>) -> Response {
    if app.agent.is_running(&id) { return bad(StatusCode::CONFLICT, "Stop the running turn before deleting this chat."); }
    let db = app.db.lock().unwrap();
    for tbl in ["message_images", "messages", "thinking_steps", "file_snapshots", "artifacts", "agent_runs", "seen"] {
        let _ = db.execute(&format!("DELETE FROM {tbl} WHERE session_id=?1"), params![id]);
    }
    let _ = db.execute("DELETE FROM sessions WHERE id=?1", params![id]);
    Json(json!({"deleted": id})).into_response()
}

pub async fn edit_message(State(app): S, Path((sid, mid)): Path<(String, i64)>, Json(body): Json<Value>) -> Response {
    if app.agent.is_running(&sid) { return bad(StatusCode::CONFLICT, "Stop the running turn before editing this chat."); }
    let Some(content) = body["content"].as_str() else { return bad(StatusCode::BAD_REQUEST, "content required") };
    let db = app.db.lock().unwrap();
    match db.execute("UPDATE messages SET content=?1 WHERE session_id=?2 AND id=?3 AND role IN ('user','assistant')", params![content, sid, mid]) {
        Ok(1) => Json(json!({"ok": true})).into_response(),
        Ok(_) => bad(StatusCode::NOT_FOUND, "message not found"),
        Err(e) => bad(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn delete_message(State(app): S, Path((sid, mid)): Path<(String, i64)>) -> Response {
    if app.agent.is_running(&sid) { return bad(StatusCode::CONFLICT, "Stop the running turn before deleting a message."); }
    let db = app.db.lock().unwrap();
    let _ = db.execute("DELETE FROM messages WHERE session_id=?1 AND id=?2", params![sid, mid]);
    Json(json!({"ok": true, "deleted": mid})).into_response()
}

pub async fn file_tree(Query(q): Query<HashMap<String, String>>) -> Response {
    let root = q.get("root").map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(tools::active_folder);
    let git_map = git_status_map(&root).await;
    let mut entries = Vec::new();
    collect_tree(&root, &root, 0, 3, &git_map, &mut entries);
    Json(json!({"root": root.to_string_lossy(), "entries": entries})).into_response()
}

async fn git_status_map(root: &std::path::Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Ok((0, out)) = tools::run("git", &["status", "--porcelain"], root, 3).await {
        for line in out.lines() {
            if line.len() > 3 {
                let code = line[..2].trim().to_string();
                let path = line[3..].trim().replace('\\', "/");
                map.insert(path, code);
            }
        }
    }
    map
}

fn collect_tree(
    root: &std::path::Path,
    dir: &std::path::Path,
    depth: usize,
    max_depth: usize,
    git: &HashMap<String, String>,
    out: &mut Vec<Value>,
) {
    if depth > max_depth || out.len() > 500 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut items: Vec<_> = rd.flatten().collect();
    items.sort_by_key(|e| (!e.file_type().map(|t| t.is_dir()).unwrap_or(false), e.file_name()));
    for entry in items {
        if out.len() > 500 {
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if matches!(name.as_str(), ".git" | "node_modules" | "target" | ".serena" | "bin") || name.ends_with(".gguf") {
            continue;
        }
        let p = entry.path();
        let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        let status = git.get(&rel).cloned().unwrap_or_default();
        out.push(json!({"name": name, "path": rel, "is_dir": is_dir, "depth": depth, "git": status}));
        if is_dir && depth < max_depth {
            collect_tree(root, &p, depth + 1, max_depth, git, out);
        }
    }
}

pub async fn file_read(Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(rel) = q.get("path") else { return bad(StatusCode::BAD_REQUEST, "missing path") };
    let root = tools::active_folder();
    let abs = match tools::safe_path(&root, rel) {
        Ok(p) => p,
        Err(e) => return bad(StatusCode::FORBIDDEN, e),
    };
    match std::fs::read_to_string(&abs) {
        Ok(content) => Json(json!({"path": rel, "content": content})).into_response(),
        Err(e) => bad(StatusCode::NOT_FOUND, e),
    }
}

pub async fn file_save(State(app): S, Json(p): Json<Value>) -> Response {
    let (Some(path), Some(content), Some(original)) =
        (p["path"].as_str(), p["content"].as_str(), p["original"].as_str())
        else { return bad(StatusCode::BAD_REQUEST, "path, content and original are required"); };
    if content.len() > 5_000_000 { return bad(StatusCode::BAD_REQUEST, "File exceeds 5 MB."); }
    let result = app.agent.while_idle(|| {
        let root = tools::active_folder();
        let file = tools::safe_path(&root, path)?;
        let current = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        if current != original { return Err("File changed on disk. Reopen it and merge your changes.".into()); }
        let tmp = file.with_file_name(format!(".forge-save-{}", std::process::id()));
        use std::io::Write;
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| e.to_string())?;
        let saved = (|| -> std::io::Result<()> {
            out.write_all(content.as_bytes())?;
            out.sync_all()?;
            std::fs::set_permissions(&tmp, std::fs::metadata(&file)?.permissions())?;
            drop(out);
            std::fs::rename(&tmp, &file)
        })();
        if saved.is_err() { let _ = std::fs::remove_file(&tmp); }
        saved.map_err(|e| e.to_string())
    });
    match result {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(e) => bad(StatusCode::CONFLICT, e),
    }
}

pub async fn undo_turn(State(app): S, Json(p): Json<Value>) -> Response {
    let sid = p["session_id"].as_str().unwrap_or("");
    let tid = p["turn_id"].as_str().unwrap_or("");
    let root = tools::active_folder();
    let res = snapshots::undo_turn(&app.db.lock().unwrap(), &root, sid, tid);
    match res {
        Ok(files) => Json(json!({"ok": true, "reverted": files})).into_response(),
        Err(e) => bad(StatusCode::BAD_REQUEST, e),
    }
}

pub async fn revert_file(State(app): S, Json(p): Json<Value>) -> Response {
    let sid = p["session_id"].as_str().unwrap_or("");
    let tid = p["turn_id"].as_str().unwrap_or("");
    let path = p["path"].as_str().unwrap_or("");
    let root = tools::active_folder();
    match snapshots::revert_file(&app.db.lock().unwrap(), &root, sid, tid, path) {
        Ok(()) => Json(json!({"ok": true, "path": path})).into_response(),
        Err(e) => bad(StatusCode::BAD_REQUEST, e),
    }
}

pub async fn get_artifact(State(app): S, Path(id): Path<String>) -> Response {
    let row: Option<(String, String, String, Option<String>)> = app
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT title, kind, content, path FROM artifacts WHERE id=?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok();
    match row {
        Some((title, kind, content, path)) => Json(json!({"id": id, "title": title, "kind": kind, "content": content, "path": path})).into_response(),
        None => bad(StatusCode::NOT_FOUND, "artifact not found"),
    }
}

async fn live_model(app: &App) -> Option<String> {
    let response = app.http.get(format!("{}/props", app.upstream))
        .timeout(Duration::from_secs(2)).send().await.ok()?.error_for_status().ok()?;
    let props: Value = response.json().await.ok()?;
    props["model_path"].as_str().or_else(|| props["model_alias"].as_str())
        .and_then(|p| p.rsplit(['/', '\\']).next()).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn same_model(a: &str, b: &str) -> bool {
    a.rsplit(['/', '\\']).next().unwrap_or(a)
        .eq_ignore_ascii_case(b.rsplit(['/', '\\']).next().unwrap_or(b))
}

pub async fn telemetry(State(app): S) -> Response {
    let up_ok = app
        .http
        .get(format!("{}/health", app.upstream))
        .timeout(Duration::from_millis(800))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false);

    let vram = match tools::run(
        "nvidia-smi",
        &["--query-gpu=memory.used,memory.total,memory.free", "--format=csv,noheader,nounits"],
        &tools::ws(),
        2,
    )
    .await
    {
        Ok((0, s)) => {
            let parts: Vec<i64> = s.trim().split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if parts.len() == 3 {
                json!({"used_mib": parts[0], "total_mib": parts[1], "free_mib": parts[2]})
            } else {
                Value::Null
            }
        }
        _ => Value::Null,
    };

    let last_tps: Option<f64> = app
        .agent
        .last_tps
        .lock()
        .unwrap()
        .or_else(|| {
            app.db
                .lock()
                .unwrap()
                .query_row(
                    "SELECT CASE WHEN latency_ms>0 THEN round(completion_tokens*1000.0/latency_ms, 2) ELSE 0 END FROM turn_metrics ORDER BY id DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .ok()
        });

    let selected_model = read_active_model();
    let live = if up_ok { live_model(&app).await } else { None };
    let active_model = live.clone().unwrap_or_else(|| selected_model.clone());
    let ctx_size: Option<u64> = if up_ok {
        match app
            .http
            .get(format!("{}/props", app.upstream))
            .timeout(Duration::from_millis(800))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v["default_generation_settings"]["n_ctx"].as_u64()),
            _ => None,
        }
    } else {
        None
    };
    let ctx_used: Option<u64> = app
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COALESCE(prompt_tokens,0) + COALESCE(completion_tokens,0) FROM turn_metrics ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get::<_, i64>(0),
        )
        .ok()
        .filter(|&n| n > 0)
        .map(|n| n as u64);

    Json(json!({
        "selected_model": selected_model,
        "live_model": live,
        "model_mismatch": live.as_deref().is_some_and(|m| !same_model(m, &selected_model)),
        "engine_online": up_ok,
        "upstream": app.upstream,
        "vram": vram,
        "ctx_size": ctx_size,
        "ctx_used": ctx_used,
        "last_tok_per_s": last_tps,
        "active_model": active_model,
        "workspace": tools::active_folder().to_string_lossy(),
    }))
    .into_response()
}

fn repo_root() -> PathBuf {
    std::env::var_os("QWEN4_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
}

fn read_active_model() -> String {
    let cfg = tools::ws().join("active_model.json");
    std::fs::read_to_string(cfg)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v["model"].as_str().map(str::to_string))
        .unwrap_or_else(|| "Qwen4-35B-A3B-abliterated-UD-Q3_K_XL-00001-of-00002.gguf".into())
}

pub async fn list_models(State(app): S) -> Response {
    let root = repo_root();
    let selected = read_active_model();
    let active = live_model(&app).await.unwrap_or_else(|| selected.clone());
    let Ok(rd) = std::fs::read_dir(&root) else {
        return Json(json!({"models": [], "active": active})).into_response();
    };
    let mut ggufs: Vec<(String, u64)> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.to_ascii_lowercase().ends_with(".gguf") {
                return None;
            }
            let len = e.metadata().ok()?.len();
            Some((name, len))
        })
        .collect();
    ggufs.sort_by(|a, b| a.0.cmp(&b.0));

    let mmprojs: Vec<String> = ggufs
        .iter()
        .filter(|(n, _)| n.to_ascii_lowercase().contains("mmproj"))
        .map(|(n, _)| n.clone())
        .collect();

    let mut models = Vec::new();
    for (name, bytes) in &ggufs {
        let lower = name.to_ascii_lowercase();
        if lower.contains("mmproj") {
            continue;
        }
        // Skip secondary shards like -00002-of-00002.gguf
        if lower.contains("-of-") && !lower.contains("-00001-of-") {
            continue;
        }
        let mut total_bytes = *bytes;
        if let Some(prefix) = name.split("-00001-of-").next().filter(|_| name.contains("-00001-of-")) {
            total_bytes = ggufs
                .iter()
                .filter(|(n, _)| n.starts_with(prefix))
                .map(|(_, b)| *b)
                .sum();
        }
        let stem = lower.split('.').next().unwrap_or("");
        let mmproj = if lower.contains("qwen4-35b") {
            mmprojs.iter().find(|m| m.eq_ignore_ascii_case("mmproj-BF16.gguf")).cloned()
        } else {
            mmprojs.iter().find(|m| !stem.is_empty() && m.to_ascii_lowercase().starts_with(stem)).cloned()
        };
        let display = name
            .replace("-00001-of-00002", "")
            .trim_end_matches(".gguf")
            .to_string();
        let is_qwen4_moe = lower.contains("qwen4-35b");
        models.push(json!({
            "file": name,
            "name": display,
            "size_gb": ((total_bytes as f64 / (1024.0 * 1024.0 * 1024.0)) * 100.0).round() / 100.0,
            "mmproj": mmproj,
            "kind": if is_qwen4_moe { "MoE + MTP" } else { "Dense" },
            "active": same_model(name, &active),
            "selected": same_model(name, &selected),
        }));
    }
    Json(json!({"models": models, "active": active})).into_response()
}

const DEFAULT_MODEL: &str = "Qwen4-35B-A3B-abliterated-UD-Q3_K_XL-00001-of-00002.gguf";

fn selected_config() -> Value {
    std::fs::read_to_string(tools::ws().join("active_model.json")).ok()
        .and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}))
}

fn model_projector(file: &str) -> Option<&'static str> {
    let lower = file.to_ascii_lowercase();
    if lower.starts_with("qwen4-35b") { Some("mmproj-BF16.gguf") }
    else if lower.starts_with("dust-research-v1-9b") { Some("dust-research-v1-9b.mmproj-f16.gguf") }
    else { None }
}

fn launch_selected(root: &std::path::Path, file: &str, ctx: u64, vision: bool, log: std::fs::File, err: std::fs::File) -> Result<std::process::Child, String> {
    if file.is_empty() || file.contains(['/', '\\']) || file.contains("..") || !file.to_ascii_lowercase().ends_with(".gguf") {
        return Err("Invalid model filename".into());
    }
    let model = root.join(file);
    if !model.is_file() { return Err(format!("Model not found: {}", model.display())); }
    let projector = model_projector(file).map(|p| root.join(p));
    if vision && projector.as_ref().is_none_or(|p| !p.is_file()) {
        return Err(format!("No matching vision projector found for {file}"));
    }
    let mut cmd = if file.eq_ignore_ascii_case(DEFAULT_MODEL) {
        let mut cmd = std::process::Command::new("powershell");
        cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(root.join("run_qwen4_supervisor.ps1"))
            .args(["-CtxSize", &ctx.to_string(), "-SkipHash", "-FastBoot"]);
        if vision { cmd.arg("-WithVision"); } else { cmd.arg("-NoVision"); }
        cmd
    } else {
        let exe = root.join("bin").join("llama-b13097").join("llama-server.exe");
        if !exe.is_file() { return Err(format!("Engine not found: {}", exe.display())); }
        let mut cmd = std::process::Command::new(exe);
        // Leave GPU layer count unset so llama.cpp can fit to available VRAM.
        cmd.arg("-m").arg(model).args(["--host", "127.0.0.1", "--port", "8079",
            "-c", &ctx.min(16384).to_string(), "-np", "1", "--fit", "on",
            "-fa", "on", "--cache-type-k", "q4_0", "--cache-type-v", "q4_0"]);
        if vision {
            cmd.arg("--mmproj").arg(projector.unwrap()).arg("--no-mmproj-offload");
        } else { cmd.arg("--no-mmproj"); }
        cmd
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.current_dir(root).stdout(log).stderr(err).spawn().map_err(|e| e.to_string())
}

pub async fn switch_model(State(_app): S, Json(p): Json<Value>) -> Response {
    let file = p["file"].as_str().unwrap_or("").trim().to_string();
    let root = repo_root();
    if file.is_empty() || file.contains(['/', '\\']) || file.contains("..") || !root.join(&file).is_file() {
        return bad(StatusCode::BAD_REQUEST, "Invalid or missing model");
    }
    let vision = p["vision"].as_bool().unwrap_or(true);
    if vision && model_projector(&file).is_none_or(|m| !root.join(m).is_file()) {
        return bad(StatusCode::BAD_REQUEST, "Matching vision projector is missing");
    }
    // Stop the managed engine before switching. Never kill unrelated servers.
    if !stop_managed_engine(&root).await { return bad(StatusCode::CONFLICT, "An unmanaged engine is listening on port 8079. Stop it before switching."); }
    let ctx = p["ctx"].as_u64().unwrap_or(16384);
    let cfg = json!({"model": file, "ctx": ctx, "vision": vision, "mmproj": model_projector(&file)});
    if let Err(e) = std::fs::write(tools::ws().join("active_model.json"), cfg.to_string()) {
        return bad(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    start_selected(&root, &file, ctx, vision)
}

pub async fn mcp_servers(State(app): S) -> Response {
    let root = repo_root();
    let cfg: Value = std::fs::read_to_string(root.join("mcp_servers.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({"mcpServers": {}}));
    let servers: Vec<Value> = cfg["mcpServers"]
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(name, spec)| {
                    json!({
                        "name": name,
                        "command": spec["command"].as_str().unwrap_or(""),
                        "args": spec["args"],
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Json(json!({"servers": servers, "qee": app.qee.stats()})).into_response()
}

fn parse_skill_frontmatter(content: &str, fallback_name: &str) -> (String, String) {
    let mut name = fallback_name.to_string();
    let mut desc = String::new();
    let Some(rest) = content.strip_prefix("---").map(|s| s.trim_start_matches(['\r', '\n'])) else {
        return (name, desc);
    };
    let Some(end) = rest.find("\n---") else {
        return (name, desc);
    };
    let fm = &rest[..end];
    let mut in_desc = false;
    for line in fm.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("name:") {
            let v = v.trim().trim_matches(['"', '\'']);
            if !v.is_empty() {
                name = v.to_string();
            }
            in_desc = false;
        } else if let Some(v) = t.strip_prefix("description:") {
            let v = v.trim().trim_start_matches(['>', '|']).trim().trim_matches(['"', '\'']);
            if !v.is_empty() {
                desc = v.to_string();
            }
            in_desc = true;
        } else if in_desc && (line.starts_with(' ') || line.starts_with('\t')) && desc.len() < 140 {
            if !desc.is_empty() {
                desc.push(' ');
            }
            desc.push_str(t);
        } else {
            in_desc = false;
        }
    }
    if desc.len() > 140 {
        desc = desc.chars().take(137).collect::<String>() + "...";
    }
    (name, desc)
}

fn collect_skill_files(dir: &std::path::Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if depth > max_depth || !dir.is_dir() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_file() {
            if p.file_name().and_then(|n| n.to_str()).map(|s| s.eq_ignore_ascii_case("SKILL.md")).unwrap_or(false) {
                out.push(p);
            }
        } else if p.is_dir() && depth < max_depth {
            collect_skill_files(&p, depth + 1, max_depth, out);
        }
    }
}

pub fn scan_antigravity_skills() -> Vec<(String, String, PathBuf)> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    let Some(home) = home else { return Vec::new() };
    let roots = [
        (home.join(".gemini").join("config").join("plugins"), 4usize),
        (home.join(".gemini").join("antigravity").join("builtin").join("skills"), 2usize),
        (home.join(".gemini").join("antigravity").join("skills"), 2usize),
    ];
    let mut files = Vec::new();
    for (root, max_d) in roots {
        collect_skill_files(&root, 0, max_d, &mut files);
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for file in files {
        let fallback = file
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Ok(raw) = std::fs::read_to_string(&file) else { continue };
        let (name, desc) = parse_skill_frontmatter(&raw, &fallback);
        let key = name.to_ascii_lowercase();
        if name.is_empty() || !seen.insert(key) {
            continue;
        }
        out.push((name, desc, file));
    }
    out.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
    out
}

pub async fn list_skills() -> Response {
    let mut skills: Vec<Value> = scan_antigravity_skills()
        .into_iter()
        .map(|(name, desc, path)| {
            json!({
                "name": name,
                "description": desc,
                "path": path.to_string_lossy(),
                "source": "antigravity",
            })
        })
        .collect();
    let seen: std::collections::HashSet<String> = skills
        .iter()
        .filter_map(|v| v["name"].as_str().map(|s| s.to_ascii_lowercase()))
        .collect();
    for p in tools::registry() {
        let name = p["name"].as_str().unwrap_or("").to_string();
        if !name.is_empty() && !seen.contains(&name.to_ascii_lowercase()) {
            skills.push(json!({
                "name": name,
                "description": p["description"].as_str().unwrap_or("Installed plugin"),
                "source": "plugin",
            }));
        }
    }
    Json(json!({"skills": skills})).into_response()
}

/// Expand `/<antigravity-skill>` tokens anywhere inside user messages.
pub fn expand_antigravity_skills(msgs: &mut Vec<Value>) {
    let skills = scan_antigravity_skills();
    if skills.is_empty() {
        return;
    }
    for m in msgs.iter_mut().filter(|m| m["role"] == "user") {
        let Some(raw) = m["content"].as_str().map(str::to_string) else { continue };
        if raw.contains("[Skill: ") {
            continue;
        }
        let mut injected = Vec::new();
        for tok in raw.split_whitespace() {
            let Some(cand) = tok.strip_prefix('/') else { continue };
            let name = cand.trim_end_matches(|c: char| ",.;:!?)]}".contains(c));
            if name.is_empty() || name.contains('/') || name.contains('\\') {
                continue;
            }
            if let Some((sname, _, path)) = skills.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(name)) {
                if let Ok(body) = std::fs::read_to_string(path) {
                    let trimmed: String = body.chars().take(6000).collect();
                    injected.push(format!("[Skill: {sname}]\n{trimmed}"));
                }
            }
        }
        if !injected.is_empty() {
            m["content"] = format!("{raw}\n\n{}", injected.join("\n\n")).into();
        }
    }
}

static ENGINE_SUPERVISOR: std::sync::LazyLock<std::sync::Mutex<Option<std::process::Child>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(None));

fn engine_launch_log() -> PathBuf {
    std::env::var_os("QWEN4_ROOT").map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
        .join("logs").join("engine-launch.log")
}

fn supervisor_state() -> (bool, Option<String>) {
    let mut child = ENGINE_SUPERVISOR.lock().unwrap();
    let running = child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
    let error = if !running {
        child.as_ref().map(|_| {
            let log = std::fs::read_to_string(engine_launch_log()).unwrap_or_default();
            log.lines().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n")
        })
    } else { None };
    (running, error)
}

pub async fn engine_status(State(app): S) -> Response {
    let ok = app
        .http
        .get(format!("{}/health", app.upstream))
        .timeout(Duration::from_millis(800))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false);
    let (starting, error) = supervisor_state();
    let live = if ok { live_model(&app).await } else { None };
    let slots: Option<Value> = if ok {
        match app.http.get(format!("{}/slots", app.upstream)).timeout(Duration::from_millis(800)).send().await {
            Ok(r) if r.status().is_success() => r.json().await.ok(),
            _ => None,
        }
    } else { None };
    let processing = slots.as_ref().and_then(Value::as_array).map(|a|
        a.iter().any(|slot| slot["is_processing"].as_bool() == Some(true)));
    let selected = read_active_model();
    let mismatch = live.as_deref().filter(|m| !same_model(m, &selected));
    let error = mismatch.map(|m| format!("Model mismatch: server loaded {m}; saved selection is {selected}. Switch models after closing the older Forge instance.")).or(error);
    Json(json!({"online": ok, "starting": starting && !ok, "error": error, "live_model": live, "processing": processing, "upstream": app.upstream})).into_response()
}

fn start_selected(root: &std::path::Path, file: &str, ctx: u64, vision: bool) -> Response {
    let mut child = ENGINE_SUPERVISOR.lock().unwrap();
    if child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
        return Json(json!({"ok": true, "starting": true})).into_response();
    }
    let path = engine_launch_log();
    if let Some(parent) = path.parent() { let _ = std::fs::create_dir_all(parent); }
    let log = match std::fs::File::create(&path) { Ok(f) => f, Err(e) => return bad(StatusCode::INTERNAL_SERVER_ERROR, e) };
    let err = match log.try_clone() { Ok(f) => f, Err(e) => return bad(StatusCode::INTERNAL_SERVER_ERROR, e) };
    match launch_selected(root, file, ctx, vision, log, err) {
        Ok(proc) => { *child = Some(proc); Json(json!({"ok": true, "starting": true, "model": file})).into_response() },
        Err(e) => bad(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn engine_start(State(app): S, Json(p): Json<Value>) -> Response {
    let cfg = selected_config();
    let file = cfg["model"].as_str().unwrap_or(DEFAULT_MODEL);
    if app.http.get(format!("{}/health", app.upstream))
        .timeout(Duration::from_secs(2)).send().await.is_ok_and(|r| r.status().is_success()) {
        match live_model(&app).await {
            Some(actual) if same_model(&actual, file) =>
                return Json(json!({"ok": true, "online": true, "model": actual})).into_response(),
            Some(actual) => return bad(StatusCode::CONFLICT, format!(
                "Port 8079 is running {actual}, while {file} is selected. Close the older Forge instance and switch models.")),
            None => return bad(StatusCode::CONFLICT, "Port 8079 is online but its model identity could not be verified."),
        }
    }
    let ctx = p["ctx"].as_u64().or_else(|| cfg["ctx"].as_u64()).unwrap_or(65536);
    let vision = p["vision"].as_bool().or_else(|| cfg["vision"].as_bool()).unwrap_or(true);
    start_selected(&repo_root(), file, ctx, vision)
}

async fn stop_managed_engine(root: &std::path::Path) -> bool {
    let pid = {
        let mut child = ENGINE_SUPERVISOR.lock().unwrap();
        child.take().and_then(|mut proc| {
            if matches!(proc.try_wait(), Ok(None)) { Some(proc.id()) } else { None }
        })
    };
    if let Some(pid) = pid {
        #[cfg(windows)]
        {
            // Terminate only the process tree created by this proxy.
            let _ = tokio::process::Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"]).output().await;
        }
        #[cfg(not(windows))]
        { let _ = pid; }
    }
    let _ = root;
    tokio::time::sleep(Duration::from_millis(500)).await;
    std::net::TcpStream::connect_timeout(&"127.0.0.1:8079".parse().unwrap(), Duration::from_millis(500)).is_err()
}

pub async fn engine_stop() -> Response {
    let stopped = stop_managed_engine(&repo_root()).await;
    Json(json!({"ok": stopped})).into_response()
}

/// Serve built `desktop/dist/` assets when available so `:8080` renders the same UI.
pub fn try_serve_dist(path: &str) -> Option<Response> {
    let root = std::env::var_os("QWEN4_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let dist = root.join("desktop").join("dist");
    if !dist.join("index.html").exists() {
        return None;
    }
    let clean = path.trim_start_matches('/');
    let rel = if clean.is_empty() { "index.html" } else { clean };
    if std::path::Path::new(rel).components().any(|c|
        !matches!(c, std::path::Component::Normal(_))
    ) {
        return None;
    }
    let candidate = dist.join(rel);
    let file = if candidate.is_file() && candidate.canonicalize().ok()
        .zip(dist.canonicalize().ok()).is_some_and(|(file, root)| file.starts_with(root)) {
        candidate
    } else if !rel.contains('.') {
        dist.join("index.html")
    } else {
        return None;
    };
    let bytes = std::fs::read(&file).ok()?;
    let mime = match file.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "json" => "application/json",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    };
    Some(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "no-store")], bytes).into_response())
}


pub async fn workspace_changes() -> Response {
    let root = tools::active_folder();
    let result = tokio::time::timeout(Duration::from_secs(8),
        tokio::process::Command::new("git").args(["status", "--porcelain=v1", "-z", "--branch", "--untracked-files=normal"])
            .current_dir(&root).kill_on_drop(true).output()).await;
    match result {
        Ok(Ok(output)) if output.status.success() => {
            let output = String::from_utf8_lossy(&output.stdout);
            let mut entries = output.split('\0');
            let branch = entries.next().unwrap_or("").trim_start_matches("## ").to_string();
            let mut files = Vec::new();
            while let Some(entry) = entries.next() {
                if entry.len() < 4 || !entry.is_char_boundary(3) { continue; }
                let status = &entry[..2];
                files.push(json!({"status": status, "path": &entry[3..]}));
                if status.contains('R') || status.contains('C') { entries.next(); }
            }
            Json(json!({"repo": true, "branch": branch, "files": files.iter().take(1000).collect::<Vec<_>>(), "count": files.len(), "root": root.to_string_lossy()})).into_response()
        }
        _ => Json(json!({"repo": false, "branch": "", "files": [], "root": root.to_string_lossy()})).into_response(),
    }
}

pub async fn browser_stream(State(app): S) -> Response {
    let stream_meta = tools::ws().join("embedded_browser_profile").join("forge-stream.json");
    let port = std::fs::read_to_string(&stream_meta)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v["port"].as_u64());
    let Some(port) = port else {
        return bad(StatusCode::SERVICE_UNAVAILABLE, "Live browser stream not started yet.");
    };
    let url = format!("http://127.0.0.1:{port}/stream");
    let Ok(resp) = app.http.get(&url).send().await else {
        return bad(StatusCode::BAD_GATEWAY, "Could not connect to live browser stream.");
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::CONNECTION, "keep-alive")
        .body(Body::from_stream(resp.bytes_stream()))
        .unwrap()
}

pub async fn resume_master_get() -> Response {
    Json(crate::resume::load_or_init_master()).into_response()
}

pub async fn resume_master_save(Json(p): Json<Value>) -> Response {
    match crate::resume::save_master(&p) {
        Ok(saved) => Json(saved).into_response(),
        Err(e) => bad(StatusCode::BAD_REQUEST, e),
    }
}

pub async fn resume_import(Json(p): Json<Value>) -> Response {
    let path = if p["use_default"] == true {
        Some(crate::resume::DEFAULT_PDF_PATH.to_string())
    } else {
        p["path"].as_str().map(str::to_string)
    };
    match tokio::task::spawn_blocking(move || crate::resume::import_pdf_profile(None, path.as_deref())).await {
        Ok(Ok(data)) => Json(data).into_response(),
        Ok(Err(e)) => bad(StatusCode::BAD_REQUEST, e),
        Err(_) => bad(StatusCode::INTERNAL_SERVER_ERROR, "PDF import failed."),
    }
}

pub async fn resume_score(Json(p): Json<Value>) -> Response {
    let profile = p.get("profile").cloned().unwrap_or_else(crate::resume::load_or_init_master);
    let jd = p["jd_text"].as_str().unwrap_or("");
    Json(crate::resume::ats_score(&profile, jd)).into_response()
}

pub async fn resume_export(State(app): S, Json(p): Json<Value>) -> Response {
    let mut profile = p.get("profile").cloned().unwrap_or_else(crate::resume::load_or_init_master);
    let template = p["template"].as_str().unwrap_or("classic_ats").to_string();
    let jd = p["jd_text"].as_str().unwrap_or("");
    let one_page = p["one_page"].as_bool().unwrap_or(true);
    if !jd.trim().is_empty() && p["auto_match_projects"].as_bool().unwrap_or(true) {
        let projects = {
            let db = app.db.lock().unwrap();
            crate::jobs_db::list_projects(&db).as_array().cloned().unwrap_or_default()
        };
        if !projects.is_empty() {
            let matched = crate::resume::match_projects_for_jd(&projects, jd, 4);
            if !matched.is_empty() {
                profile["matched_projects"] = json!(matched);
            }
        }
    }
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let out_dir = tools::ws().join("resume").join("exports");
    let _ = std::fs::create_dir_all(&out_dir);
    let out_path = out_dir.join(format!("resume_{template}_{ts}.pdf"));
    let req = json!({
        "action": "render_pdf",
        "profile": profile,
        "template": template,
        "onePage": one_page,
        "outputPath": out_path.to_string_lossy()
    });
    match tools::browser_pane(req, false).await {
        Ok(res) => {
            let score = crate::resume::ats_score(&profile, jd)["score"].as_i64().unwrap_or(0);
            let db = app.db.lock().unwrap();
            let _ = crate::jobs_db::save_resume_version(&db, &json!({
                "name": format!("Resume ({template})"),
                "template": template,
                "target_role": p["target_role"].as_str().unwrap_or(""),
                "target_company": p["target_company"].as_str().unwrap_or(""),
                "data": profile,
                "pdf_path": out_path.to_string_lossy(),
                "ats_score": score
            }));
            Json(res).into_response()
        }
        Err(e) => bad(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn jobs_list(State(app): S, Query(q): Query<HashMap<String, String>>) -> Response {
    let status = q.get("status").map(String::as_str);
    let db = app.db.lock().unwrap();
    Json(crate::jobs_db::list_applications(&db, status)).into_response()
}

pub async fn jobs_check(State(app): S, Json(p): Json<Value>) -> Response {
    let db = app.db.lock().unwrap();
    Json(crate::jobs_db::check_eligibility(&db, &p)).into_response()
}

pub async fn jobs_log(State(app): S, Json(p): Json<Value>) -> Response {
    let db = app.db.lock().unwrap();
    match crate::jobs_db::log_application(&db, &p) {
        Ok(v) => Json(v).into_response(),
        Err(e) => bad(StatusCode::BAD_REQUEST, e),
    }
}

pub async fn jobs_status(State(app): S, Json(p): Json<Value>) -> Response {
    let id = p["id"].as_i64().unwrap_or(0);
    let status = p["status"].as_str().unwrap_or("queued");
    let note = p["note"].as_str();
    let db = app.db.lock().unwrap();
    match crate::jobs_db::update_application_status(&db, id, status, note) {
        Ok(v) => Json(v).into_response(),
        Err(e) => bad(StatusCode::BAD_REQUEST, e),
    }
}

pub async fn jobs_export_csv(State(app): S) -> Response {
    let csv = {
        let db = app.db.lock().unwrap();
        crate::jobs_db::export_csv(&db)
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/csv; charset=utf-8")
        .header(header::CONTENT_DISPOSITION, "attachment; filename=\"applied_jobs.csv\"")
        .body(Body::from(csv))
        .unwrap()
}

pub async fn projects_list(State(app): S) -> Response {
    let db = app.db.lock().unwrap();
    Json(crate::jobs_db::list_projects(&db)).into_response()
}

pub async fn projects_sync(State(app): S, Json(p): Json<Value>) -> Response {
    let gh_url = {
        let db = app.db.lock().unwrap();
        let settings = crate::jobs_db::get_settings(&db);
        p["github_url"].as_str()
            .or_else(|| settings["github_url"].as_str())
            .unwrap_or("https://github.com/Jeevamoorthy")
            .to_string()
    };
    let token = p["token"].as_str();
    match crate::resume::fetch_github_projects(&app.http, &gh_url, token).await {
        Ok(projects) => {
            let mut synced = 0usize;
            let db = app.db.lock().unwrap();
            for proj in &projects {
                if crate::jobs_db::upsert_project(&db, proj).is_ok() { synced += 1; }
            }
            Json(json!({"synced": synced, "projects": projects})).into_response()
        }
        Err(e) => bad(StatusCode::BAD_GATEWAY, e),
    }
}

pub async fn ideas_list(State(app): S) -> Response {
    let db = app.db.lock().unwrap();
    Json(json!({
        "ideas": crate::jobs_db::list_project_ideas(&db),
        "gaps": crate::jobs_db::top_skill_gaps(&db, 15)
    })).into_response()
}

pub async fn ideas_generate(State(app): S) -> Response {
    let db = app.db.lock().unwrap();
    Json(crate::jobs_db::generate_project_ideas(&db)).into_response()
}

pub async fn profile_settings_get(State(app): S) -> Response {
    let db = app.db.lock().unwrap();
    Json(crate::jobs_db::get_settings(&db)).into_response()
}

pub async fn profile_settings_set(State(app): S, Json(p): Json<Value>) -> Response {
    let Some(key) = p["key"].as_str() else { return bad(StatusCode::BAD_REQUEST, "Missing key."); };
    let val = p["value"].as_str().unwrap_or("");
    let db = app.db.lock().unwrap();
    match crate::jobs_db::set_setting(&db, key, val) {
        Ok(()) => Json(json!({"ok": true, "key": key})).into_response(),
        Err(e) => bad(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[cfg(test)]
mod model_selection_tests {
    use super::*;
    #[test]
    fn model_identity_compares_filenames() {
        assert!(same_model(r"C:\models\dust.gguf", "dust.gguf"));
        assert!(!same_model("qwen.gguf", "dust.gguf"));
    }
    #[test]
    fn image_validation_rejects_invalid_or_unsupported_data() {
        assert!(valid_image("data:image/png;base64,iVBORw0KGgo="));
        assert!(!valid_image("data:image/png;base64,SGVsbG8="));
        assert!(!valid_image("data:image/svg+xml;base64,PHN2Zz4="));
        assert!(!valid_image("file:///C:/image.png"));
    }
    #[test]
    fn projectors_are_model_specific() {
        assert_eq!(model_projector("dust-research-v1-9b.Q8_0.gguf"), Some("dust-research-v1-9b.mmproj-f16.gguf"));
        assert_eq!(model_projector(DEFAULT_MODEL), Some("mmproj-BF16.gguf"));
        assert_eq!(model_projector("unknown.gguf"), None);
    }
}
