//! Localhost proxy in front of llama-server: persistence, tool spill, compaction, UI addon, HTTP MCP.
use crate::tools::{self, ws};
use axum::{body::{Body, Bytes}, extract::{DefaultBodyLimit, Query, Request, State}, http::{header, HeaderMap, Method, StatusCode, Uri},
    middleware::{self, Next}, response::{IntoResponse, Response}, routing::{get, post}, Json, Router};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::{Arc, LazyLock, Mutex}, time::{SystemTime, UNIX_EPOCH}};

const ADDON: &str = include_str!("addon.html");
const SPILL_AT: usize = 6000;
const RESERVE_GEN: usize = 4096;
const OPEN: &str = "<work_in_progress_summary>";
const CLOSE: &str = "</work_in_progress_summary>";
const PLUGIN_RULE: &str = "[STRICT_PLUGIN_RULE]\nWhen the user gives a GitHub/Git URL to install or set up a plugin:\n\
1. NEVER manually curl, fetch release JSONs, or read full READMEs across multiple turns.\n\
2. Immediately call `install_plugin` (`{\"url\": \"<git_url>\", \"install_deps\": true}`) in ONE step.\n\
3. Only after installation, report the installed path/binary and any MCP config needed, then stop.";

pub(crate) struct App {
    pub db: Arc<Mutex<Connection>>,
    pub http: reqwest::Client,
    pub upstream: String,
    pub qee: Arc<crate::qee::Qee>,
    pub agent: Arc<crate::agent::AgentHub>,
}
type S = State<Arc<App>>;

fn now() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64() }
fn hex(b: &[u8]) -> String { b.iter().take(16).map(|x| format!("{x:02x}")).collect() }
fn role(m: &Value) -> &str { m["role"].as_str().unwrap_or("") }
/// Text of a message; image parts are skipped so base64 never reaches counts or summaries.
fn text(m: &Value) -> String {
    match &m["content"] {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}
fn redact(s: &str) -> String {
    static RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(
        r#"(?i)(api[_-]?key|token|secret|password)\s*[:=]\s*['"]?[A-Za-z0-9_\-.]{12,}['"]?"#).unwrap());
    RE.replace_all(s, "$1=[REDACTED]").into_owned()
}

/// Expand /plugin commands in EVERY user turn, so history stays byte-identical and the KV cache keeps hitting.
pub(crate) fn prepare(msgs: &mut Vec<Value>) {
    for m in msgs.iter_mut().filter(|m| role(m) == "user") {
        let Some(raw) = m["content"].as_str().map(str::to_string) else { continue };
        if raw.contains("[Plugin: ") { continue; }
        let trimmed = raw.trim();
        let mut found: Vec<(String, Value)> = Vec::new();
        for tok in trimmed.split_whitespace() {
            let Some(cand) = tok.strip_prefix('/') else { continue };
            let name = cand.trim_end_matches(|c: char| ",.;:!?)]}".contains(c));
            if name.is_empty() || name.contains('/') || name.contains('\\') { continue; }
            if let Some(e) = tools::find_plugin(name) {
                let key = name.to_ascii_lowercase();
                if !found.iter().any(|(k, _)| k == &key) { found.push((key, e)); }
            }
        }
        if found.is_empty() { continue; }
        if found.len() == 1 && trimmed.starts_with('/') {
            let rest = trimmed.trim_start_matches('/');
            let (_, task) = rest.split_once(' ').unwrap_or((rest, ""));
            m["content"] = tools::plugin_prompt(&found[0].1, task.trim()).into();
        } else {
            let blocks: Vec<String> = found.iter().map(|(_, e)| tools::plugin_prompt(e, "")).collect();
            m["content"] = format!("{}\n\n{}", trimmed, blocks.join("\n\n")).into();
        }
    }
    if !msgs.iter().any(|m| role(m) == "system" && text(m).contains("[STRICT_PLUGIN_RULE]")) {
        match msgs.first_mut() {
            Some(m) if role(m) == "system" && m["content"].is_string() =>
                m["content"] = format!("{}\n\n{PLUGIN_RULE}", text(m).trim_end()).into(),
            _ => msgs.insert(0, json!({"role": "system", "content": PLUGIN_RULE})),
        }
    }
    let cwd_rule = format!(
        "[ACTIVE_WORKING_DIRECTORY]\nThe user's selected project working directory is: {}\n\
        ALWAYS save, create, edit, and run session code/files inside this directory (ignore any default server process CWD).\n\n\
        [JOB_AND_BROWSER_RULES]\n\
        Candidate: Jeeva M I (B.Tech AI & DS 2023-2027, Coimbatore, India; 2 internships; GitHub: https://github.com/Jeevamoorthy; LinkedIn: https://linkedin.com/in/jeeva-m-i).\n\
        Files: resume_profile.md | job_application_rules.md | Qwen4_Workspace/resume/master_profile.json | Qwen4_Workspace/resume/github_projects.json | Qwen4_Workspace/jobs_tracker.db & .csv.\n\
        Tools (fast-browser MCP): fast_status, fast_search_and_filter, fast_scan_jobs (computes exact min_lpa/max_lpa/salary_ok), fast_open_job, fast_click_text, fast_fill_batch, fast_build_tailored_resume, fast_log_job.\n\
        1. Rotate searches across India (India, Remote, Bengaluru, Chennai, Hyderabad, Pune, Mumbai, Delhi NCR, Coimbatore) & Worldwide Remote - never Coimbatore only.\n\
        2. Find ONE eligible job -> verify -> build tailored 1-page ATS PDF -> apply (or log) -> next.\n\
        3. Salary floors: India >= 6 LPA; Foreign remote (from India) >= 9-10 LPA eq; Foreign countries >= 12 LPA eq (US $15k, UK £12k, EU €13.5k, SG SGD 20k, AU AUD 22k, CA CAD 20k, UAE AED 53k). Trust salary_ok from fast_scan_jobs; never approximate math.\n\
        4. Skip 2+ yrs full-time, senior/manager titles (skip_senior: true), US/EU-only without India remote, and visa-required roles.\n\
        5. On Indeed: auto-apply ONLY via 'Apply with Indeed'. For good-match 'Apply on company site' roles, build tailored PDF then call fast_log_job with status='saved_external', url, and resume_pdf.\n\
        6. NEVER submit raw Document from jeevamissvmins34.pdf or auto-attached old resumes. Always replace with pdf_path from fast_build_tailored_resume. Never invent skills or use AI clichés.\n\
        7. Skip LinkedIn scraping. Never use curl/webfetch/Invoke-WebRequest on job boards. Pause immediately on CAPTCHA/Cloudflare/login.",
        tools::active_folder().display()
    );
    if let Some(m) = msgs.first_mut().filter(|m| role(m) == "system" && m["content"].is_string()) {
        let cur = text(m);
        let cleaned = match cur.find("[ACTIVE_WORKING_DIRECTORY]") {
            Some(idx) => cur[..idx].trim_end(),
            None => cur.trim_end(),
        };
        m["content"] = format!("{cleaned}\n\n{cwd_rule}").into();
    }
}

/// Deterministic truncation of large tool results; the full text goes to disk.
fn spill(msgs: &mut [Value]) {
    for m in msgs.iter_mut().filter(|m| role(m) == "tool") {
        let Some(c) = m["content"].as_str() else { continue };
        // byte length is always >= char count, so this cheap check lets the (vast majority of)
        // small tool outputs skip the char-boundary scan below entirely.
        if c.len() <= SPILL_AT || c.contains("; full output saved to ") { continue; }
        // one pass over the string instead of three (count, then take, then skip);
        // char boundary offsets are collected once and reused for both the head and tail slices.
        let idx: Vec<usize> = c.char_indices().map(|(i, _)| i).collect();
        let n = idx.len();
        if n <= SPILL_AT { continue; }
        let path = ws().join("tool_outputs").join(format!("tool_{}.txt", hex(&Sha256::digest(c))));
        if !path.exists() && std::fs::write(&path, c).is_err() { continue; } // never truncate what we failed to save
        let head = &c[..idx[1200]];
        let tail = &c[idx[n - 800]..];
        let lines = c.bytes().filter(|&b| b == b'\n').count() + 1;
        m["content"] = format!("{head}\n\n... [TRUNCATED {n} chars, {lines} lines; full output saved to {} — use read_file with offset or search] ...\n\n{tail}", path.display()).into();
    }
}

/// h[i] identifies the conversation prefix ending at message i.
fn chain(msgs: &[Value]) -> Vec<String> {
    let mut prev = String::new();
    msgs.iter().map(|m| {
        prev = hex(&Sha256::digest(format!("{prev}{m}")));
        prev.clone()
    }).collect()
}

/// `hashes` must line up 1:1 with `non_sys` (see `chain`); callers that already computed it
/// for this exact non-system slice should pass it in rather than paying for a second SHA-256 pass.
fn persist(app: &App, sid: &str, non_sys: &[Value], hashes: &[String]) -> rusqlite::Result<()> {
    let mut db = app.db.lock().unwrap();
    let tx = db.transaction()?;
    tx.execute("INSERT OR IGNORE INTO sessions (id, created_at, title) VALUES (?1, ?2, 'Session')", params![sid, now()])?;
    for (m, h) in non_sys.iter().zip(hashes) {
        if tx.execute("INSERT OR IGNORE INTO seen (session_id, hash) VALUES (?1, ?2)", params![sid, h])? == 1 {
            tx.execute("INSERT INTO messages (session_id, role, content, tool_calls_json, tool_call_id, created_at) VALUES (?1,?2,?3,?4,?5,?6)",
                params![sid, role(m), redact(&text(m)), m.get("tool_calls").map(|t| redact(&t.to_string())), m["tool_call_id"].as_str(), now()])?;
        }
    }
    tx.commit()
}

/// Index where the verbatim tail starts; never separates tool results from their call.
fn split_at(msgs: &[Value], keep: usize) -> usize {
    let mut cut = msgs.len().saturating_sub(keep);
    while cut > 0 && role(&msgs[cut]) == "tool" { cut -= 1; }
    cut
}

/// Rebuild: one leading system message (Qwen templates reject a second one) + tail with a user turn.
fn assemble(sys: &[Value], summary: &str, non_sys: &[Value], cut: usize) -> Vec<Value> {
    let block = format!("{OPEN}\n{summary}\n{CLOSE}");
    let mut base = sys.iter().map(text).collect::<Vec<_>>().join("\n\n");
    if !base.is_empty() { base += "\n\n"; }
    let mut out = vec![json!({"role": "system", "content": base + &block})];
    if !non_sys[cut..].iter().any(|m| role(m) == "user") {
        out.extend(non_sys[..cut].iter().rev().find(|m| role(m) == "user").cloned());
    }
    out.extend_from_slice(&non_sys[cut..]);
    out
}

async fn upstream(app: &App, path: &str, body: &Value) -> Result<Value, String> {
    let r = app.http.post(format!("{}{path}", app.upstream)).json(body).send().await.map_err(|e| e.to_string())?;
    r.error_for_status().map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())
}

/// Context size the server is actually running with (the supervisor may lower it on recovery).
async fn ctx_size(app: &App) -> usize {
    static CACHED: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    if let Some(&n) = CACHED.get() { return n; }
    if let Some(n) = std::env::var("CTX_SIZE").ok().and_then(|s| s.parse().ok()) {
        let _ = CACHED.set(n);
        return n;
    }
    let props: Option<Value> = match app.http.get(format!("{}/props", app.upstream)).send().await {
        Ok(r) => r.json().await.ok(), Err(_) => None,
    };
    if let Some(n) = props.and_then(|p| p["default_generation_settings"]["n_ctx"].as_u64()) {
        let n = n as usize;
        let _ = CACHED.set(n);
        return n;
    }
    16_384
}

async fn count_tokens(app: &App, msgs: &[Value], tools: &Value) -> usize {
    let exact = async {
        let r = upstream(app, "/apply-template", &json!({"messages": msgs, "tools": tools})).await?;
        let t = upstream(app, "/tokenize", &json!({"content": r["prompt"], "add_special": true})).await?;
        t["tokens"].as_array().map(Vec::len).ok_or_else(|| "no tokens".to_string())
    };
    RESERVE_GEN + exact.await.unwrap_or_else(|_| (msgs.iter().map(|m| text(m).len()).sum::<usize>() + tools.to_string().len()) / 3)
}

async fn summarize(app: &App, blocks: &[String]) -> Result<String, String> {
    let prompt = format!("Compress this conversation/work segment into a dense structured summary. \
        Preserve: decisions, file paths, constraints, completed work, unresolved errors, and pending actions.\n\n{}", blocks.join("\n"));
    let r = upstream(app, "/v1/chat/completions", &json!({"messages": [{"role": "user", "content": prompt}], "max_tokens": 900,
        "temperature": 0.1, "reasoning_budget": 0, "chat_template_kwargs": {"enable_thinking": false}})).await?;
    let s = r["choices"][0]["message"]["content"].as_str().unwrap_or("").trim().to_string();
    if s.is_empty() { Err("empty summary".into()) } else { Ok(s) } // never replace history with nothing
}

/// Returns true if `msgs` was rewritten. Summaries are cached by prefix hash and reused on later turns.
/// `hashes_hint`, when given, must be the chain for exactly this `msgs`' non-system messages
/// (callers in `chat` already compute it once for `persist`); otherwise it is computed here.
async fn compact(app: &App, msgs: &mut Vec<Value>, tools: &Value, force: bool, hashes_hint: Option<&[String]>) -> bool {
    let (mut sys, non_sys): (Vec<Value>, Vec<Value>) = msgs.iter().cloned().partition(|m| role(m) == "system");
    let hashes = match hashes_hint {
        Some(h) if h.len() == non_sys.len() => h.to_vec(),
        _ => chain(&non_sys),
    };

    // A summary already inside the system prompt (client kept a compacted history) is folded into the next one.
    let mut prior = String::new();
    for m in &mut sys {
        let t = text(m);
        if let Some((a, b)) = t.split_once(OPEN).and_then(|(a, r)| r.split_once(CLOSE).map(|(s, z)| { prior = s.trim().into(); (a, z) })) {
            m["content"] = format!("{a}{b}").trim().into();
        }
    }
    let cached = {
        let db = app.db.lock().unwrap();
        (0..hashes.len()).rev().find_map(|i| db.query_row("SELECT summary FROM prefix_summaries WHERE hash = ?1", [&hashes[i]], |r| r.get::<_, String>(0))
            .optional().ok().flatten().map(|s| (i + 1, s)))
    };
    let (mut done, mut changed) = (0, false);
    if let Some((cut, s)) = cached {
        *msgs = assemble(&sys, &s, &non_sys, cut);
        (done, prior, changed) = (cut, s, true);
    }

    let trigger = ctx_size(app).await * 3 / 4;
    if !force {
        let chars: usize = msgs.iter().map(|m| text(m).len() + m["tool_calls"].to_string().len()
            + m["content"].as_array().map_or(0, |a| a.iter().filter(|p| p["type"] != "text").count() * 4000)).sum();
        if chars + tools.to_string().len() < trigger * 2 || count_tokens(app, msgs, tools).await < trigger { return changed; }
    }
    let cut = split_at(&non_sys, 4);
    if cut <= done { return changed; }

    let blocks: Vec<String> = non_sys[done..cut].iter().map(|m| {
        let mut c = text(m);
        if let Some(t) = m.get("tool_calls") { c += &format!(" [ToolCalls: {}]", t.to_string().chars().take(600).collect::<String>()); }
        format!("{}: {}", role(m).to_uppercase(), c.chars().take(2000).collect::<String>())
    }).collect();
    let result = async {
        let mut parts = if prior.is_empty() { vec![] } else { vec![prior.clone()] };
        for chunk in blocks.chunks(12) { parts.push(summarize(app, chunk).await?); }
        if parts.len() > 2 { summarize(app, &parts).await } else { Ok(parts.join("\n---\n")) }
    }.await;
    match result {
        Ok(s) => {
            let _ = app.db.lock().unwrap().execute("INSERT OR REPLACE INTO prefix_summaries (hash, summary, created_at) VALUES (?1,?2,?3)",
                params![hashes[cut - 1], s, now()]);
            *msgs = assemble(&sys, &s, &non_sys, cut);
            changed = true;
        }
        Err(e) => eprintln!("compaction skipped: {e}"),
    }
    changed
}

fn fail(code: StatusCode, e: impl ToString) -> Response { (code, Json(json!({"error": e.to_string()}))).into_response() }

fn pass(r: reqwest::Response) -> Response {
    let mut b = Response::builder().status(r.status().as_u16());
    for (k, v) in r.headers() {
        if !["transfer-encoding", "connection", "content-length", "access-control-allow-origin"].contains(&k.as_str()) {
            b = b.header(k.as_str(), v.as_bytes());
        }
    }
    b.body(Body::from_stream(r.bytes_stream())).unwrap()
}

/// Enforce Qwen4 thinking vs. non-thinking sampling profiles, adaptive reasoning effort, and budgets.
fn apply_decode_health_guard(payload: &mut Value, msgs: &[Value]) -> (&'static str, usize, usize) {
    let Some(obj) = payload.as_object_mut() else { return ("none", 0, 1024) };
    obj.entry("cache_prompt").or_insert_with(|| json!(true));
    let explicit_effort = obj.remove("reasoning_effort").and_then(|v| v.as_str().map(|s| s.to_ascii_lowercase()));
    let explicit_think = obj.get("chat_template_kwargs").and_then(|k| k["enable_thinking"].as_bool());
    let effort: &'static str = match explicit_effort.as_deref() {
        Some("none") | Some("off") => "none",
        Some("low") => "low",
        Some("medium") => "medium",
        Some("high") => "high",
        _ => match explicit_think {
            Some(false) => "none",
            Some(true) => "high",
            None => match msgs.last() {
                Some(m) if role(m) == "user" => {
                    let t = text(m).to_ascii_lowercase();
                    if t.len() > 450 || ["architect", "refactor", "design", "crash", "security", "race"]
                        .iter().any(|kw| t.contains(kw)) { "high" }
                    else if t.len() > 220 || ["debug", "plan", "analyze"]
                        .iter().any(|kw| t.contains(kw)) { "medium" }
                    else if t.len() > 120 { "low" }
                    else { "none" }
                }
                _ => "none",
            },
        },
    };
    let has_tools = obj.get("tools").and_then(|t| t.as_array()).is_some_and(|a| !a.is_empty());
    let (needs_thinking, default_r_budget, default_max_tokens) = match (effort, has_tools) {
        ("high", true) => (true, 4096usize, 16384usize),
        ("high", false) => (true, 4096usize, 8192usize),
        ("medium", true) => (true, 1536usize, 12288usize),
        ("medium", false) => (true, 1536usize, 4096usize),
        ("low", true) => (true, 512usize, 8192usize),
        ("low", false) => (true, 512usize, 2048usize),
        (_, true) => (false, 0usize, 8192usize),
        (_, false) => (false, 0usize, 2048usize),
    };
    let kwargs = obj.entry("chat_template_kwargs").or_insert_with(|| json!({}));
    if let Some(k) = kwargs.as_object_mut() {
        k.entry("enable_thinking").or_insert_with(|| json!(needs_thinking));
    }
    let r_budget = obj.entry("reasoning_budget").or_insert_with(|| json!(default_r_budget))
        .as_u64().map_or(default_r_budget, |v| v as usize);
    let min_tool_max = if has_tools { r_budget.saturating_add(8192) } else { default_max_tokens };
    let caller_max = obj.get("max_tokens").and_then(|v| v.as_u64()).map(|v| v as usize);
    let max_tok = match caller_max {
        Some(m) if has_tools && m < min_tool_max => {
            obj.insert("max_tokens".into(), json!(min_tool_max));
            min_tool_max
        }
        Some(m) => m,
        None => {
            obj.insert("max_tokens".into(), json!(default_max_tokens));
            default_max_tokens
        }
    };
    if needs_thinking {
        obj.entry("temperature").or_insert_with(|| json!(1.0));
        obj.entry("top_p").or_insert_with(|| json!(0.95));
        obj.entry("top_k").or_insert_with(|| json!(20));
        obj.entry("min_p").or_insert_with(|| json!(0.01));
        obj.entry("presence_penalty").or_insert_with(|| json!(0.0));
    } else {
        obj.entry("temperature").or_insert_with(|| json!(0.7));
        obj.entry("top_p").or_insert_with(|| json!(0.8));
        obj.entry("top_k").or_insert_with(|| json!(20));
        obj.entry("min_p").or_insert_with(|| json!(0.01));
        obj.entry("presence_penalty").or_insert_with(|| json!(1.5));
    }
    (effort, r_budget, max_tok)
}

/// Phase 5: tune reasoning_budget from recent turn_metrics when >= 5 samples exist for `effort`.
fn adaptive_budget_for_effort(db: &Connection, effort: &str, default_budget: usize) -> usize {
    if default_budget == 0 { return 0; }
    let Ok((cnt, avg_think)) = db.query_row(
        "SELECT COUNT(*), COALESCE(AVG(thinking_tokens), 0.0) FROM (SELECT thinking_tokens FROM turn_metrics WHERE effort = ?1 ORDER BY id DESC LIMIT 20)",
        [effort], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)),
    ) else { return default_budget };
    if cnt < 5 { return default_budget; }
    if avg_think < default_budget as f64 * 0.45 {
        ((avg_think * 1.35).round() as usize).clamp(256, default_budget)
    } else if avg_think > default_budget as f64 * 0.9 && default_budget < 4096 {
        ((default_budget as f64 * 1.25).round() as usize).min(4096)
    } else {
        default_budget
    }
}

/// Measure thinking tokens from upstream usage details, `reasoning_content`, or `<think>` blocks.
fn measure_thinking_tokens(res: &Value) -> usize {
    if let Some(n) = res["usage"]["completion_tokens_details"]["reasoning_tokens"].as_u64() {
        return n as usize;
    }
    let msg = &res["choices"][0]["message"];
    if let Some(rc) = msg["reasoning_content"].as_str().filter(|s| !s.is_empty()) {
        return rc.len().div_ceil(4);
    }
    if let Some(c) = msg["content"].as_str() {
        if let (Some(a), Some(b)) = (c.find("<think>"), c.find("</think>")) {
            if b > a + 7 {
                return c[a + 7..b].trim().len().div_ceil(4);
            }
        }
    }
    0
}

/// Recover Qwen4 tool calls when the opening `<tool_call>` tag is dropped before `</tool_call>`.
fn repair_tool_calls(res: &mut Value) {
    let Some(choices) = res["choices"].as_array_mut() else { return };
    for ch in choices {
        let msg = &mut ch["message"];
        if msg["tool_calls"].as_array().is_some_and(|a| !a.is_empty()) { continue; }
        let Some(content) = msg["content"].as_str().map(str::to_string) else { continue };
        let Some(end_idx) = content.find("</tool_call>") else { continue };
        let before = &content[..end_idx];
        let (cut_at, parsed) = if let Some(start_idx) = before.rfind("<tool_call>") {
            let s = before[start_idx + "<tool_call>".len()..].trim();
            let Ok(v) = serde_json::from_str::<Value>(s) else { continue };
            (start_idx, v)
        } else {
            let Some(found) = before.match_indices('{').find_map(|(idx, _)| {
                serde_json::from_str::<Value>(before[idx..].trim()).ok().filter(|v| v["name"].is_string()).map(|v| (idx, v))
            }) else { continue };
            found
        };
        let Some(name) = parsed["name"].as_str() else { continue };
        let args = match &parsed["arguments"] {
            Value::String(s) => s.clone(),
            v @ Value::Object(_) => v.to_string(),
            _ => "{}".to_string(),
        };
        msg["tool_calls"] = json!([{
            "id": "call_repair_0",
            "type": "function",
            "function": { "name": name, "arguments": args }
        }]);
        let cleaned = format!("{}{}", content[..cut_at].trim_end(), content[end_idx + "</tool_call>".len()..].trim_start());
        msg["content"] = if cleaned.is_empty() { Value::Null } else { Value::String(cleaned) };
        ch["finish_reason"] = json!("tool_calls");
    }
}

async fn chat(State(app): S, headers: HeaderMap, Json(mut payload): Json<Value>) -> Response {
    let Some(mut msgs) = payload["messages"].as_array().cloned() else { return fail(StatusCode::BAD_REQUEST, "messages required") };
    prepare(&mut msgs);
    let given = headers.get("x-session-id").and_then(|v| v.to_str().ok()).map(String::from)
        .or_else(|| payload.as_object_mut().and_then(|o| o.remove("session_id")).and_then(|v| v.as_str().map(String::from)));
    let sid = given.unwrap_or_else(|| format!("ui-{}", hex(&Sha256::digest(
        msgs.iter().find(|m| role(m) != "system").unwrap_or(&Value::Null).to_string()))));
    spill(&mut msgs);
    // Computed once and reused: `persist` and `compact` both need the hash chain over the exact
    // same non-system slice of `msgs` at this point in the request, so hashing it twice (or three
    // times, on the context-overflow retry below) was pure wasted CPU on every single turn.
    let non_sys: Vec<Value> = msgs.iter().filter(|m| role(m) != "system").cloned().collect();
    let hashes = chain(&non_sys);
    if let Err(e) = persist(&app, &sid, &non_sys, &hashes) { eprintln!("persist failed: {e}"); }
    let tools = payload["tools"].clone();
    let original = msgs.clone();
    let mut compacted = compact(&app, &mut msgs, &tools, false, Some(&hashes)).await;
    let had_explicit_budget = payload.get("reasoning_budget").is_some();
    let (effort, mut r_budget, max_tok) = apply_decode_health_guard(&mut payload, &msgs);
    if !had_explicit_budget && r_budget > 0 {
        let tuned = adaptive_budget_for_effort(&app.db.lock().unwrap(), effort, r_budget);
        if tuned != r_budget {
            r_budget = tuned;
            payload["reasoning_budget"] = json!(tuned);
        }
    }
    let t0 = std::time::Instant::now();

    for retry in [false, true] {
        payload["messages"] = msgs.clone().into();
        let r = match app.http.post(format!("{}/v1/chat/completions", app.upstream)).json(&payload).send().await {
            Ok(r) => r, Err(e) => return fail(StatusCode::BAD_GATEWAY, e),
        };
        if r.status() == 400 && !retry {
            let body = r.text().await.unwrap_or_default();
            if body.contains("context") {
                msgs = original.clone();
                if compact(&app, &mut msgs, &tools, true, Some(&hashes)).await { compacted = true; continue; }
            }
            return (StatusCode::BAD_REQUEST, [(header::CONTENT_TYPE, "application/json")], body).into_response();
        }
        if payload["stream"] == true || !r.status().is_success() { return pass(r); }
        return match r.json::<Value>().await {
            Ok(mut res) => {
                repair_tool_calls(&mut res);
                let thinking_tokens = measure_thinking_tokens(&res);
                let prompt_tokens = res["usage"]["prompt_tokens"].as_u64().unwrap_or(0) as usize;
                let completion_tokens = res["usage"]["completion_tokens"].as_u64().unwrap_or(0) as usize;
                let latency_ms = t0.elapsed().as_millis() as usize;
                let _ = app.db.lock().unwrap().execute(
                    "INSERT INTO turn_metrics (session_id, effort, reasoning_budget, max_tokens, prompt_tokens, completion_tokens, thinking_tokens, latency_ms, created_at)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                    params![sid, effort, r_budget as i64, max_tok as i64, prompt_tokens as i64, completion_tokens as i64, thinking_tokens as i64, latency_ms as i64, now()],
                );
                res["_proxy"] = json!({
                    "session_id": sid,
                    "compacted": compacted,
                    "estimated_prompt_tokens": res["usage"]["prompt_tokens"],
                    "reasoning_effort": effort,
                    "reasoning_budget": r_budget,
                    "max_tokens": max_tok,
                    "thinking_tokens": thinking_tokens,
                    "latency_ms": latency_ms
                });
                Json(res).into_response()
            }
            Err(e) => fail(StatusCode::BAD_GATEWAY, e),
        };
    }
    unreachable!()
}

async fn compact_now(State(app): S, Json(p): Json<Value>) -> Response {
    let mut msgs = p["messages"].as_array().cloned().unwrap_or_default();
    spill(&mut msgs);
    let did = compact(&app, &mut msgs, &p["tools"], true, None).await;
    let tokens = count_tokens(&app, &msgs, &p["tools"]).await;
    Json(json!({"compacted": did, "messages": msgs, "tokens": tokens})).into_response()
}

fn rows(app: &App, sql: &str, p: impl rusqlite::Params, cols: &[&str]) -> rusqlite::Result<Vec<Value>> {
    let db = app.db.lock().unwrap();
    let mut st = db.prepare(sql)?;
    let out = st.query_map(p, |r| {
        let mut o = serde_json::Map::new();
        for (i, c) in cols.iter().enumerate() {
            o.insert(c.to_string(), match r.get_ref(i)? {
                rusqlite::types::ValueRef::Integer(n) => n.into(),
                rusqlite::types::ValueRef::Real(n) => n.into(),
                rusqlite::types::ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned().into(),
                _ => Value::Null,
            });
        }
        Ok(Value::Object(o))
    })?.collect();
    out
}

async fn search(State(app): S, Query(q): Query<HashMap<String, String>>) -> Response {
    // quote every term so input like `foo-bar` or `a:b` is not parsed as FTS5 syntax
    let m = q.get("q").map_or("", |s| s).split_whitespace().map(|t| format!("\"{}\"", t.replace('"', "\"\""))).collect::<Vec<_>>().join(" ");
    if m.is_empty() { return Json(json!({"results": []})).into_response(); }
    match rows(&app, "SELECT rowid, session_id, role, substr(content,1,240) FROM messages_fts WHERE messages_fts MATCH ?1 LIMIT 15",
        [m], &["rowid", "session_id", "role", "snippet"]) {
        Ok(r) => Json(json!({"results": r})).into_response(),
        Err(e) => fail(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn api(State(app): S, method: Method, uri: Uri, body: Bytes) -> Response {
    let p: Value = serde_json::from_slice(&body).unwrap_or_default();
    let s = |k: &str| p[k].as_str().unwrap_or("").to_string();
    let result: Result<Value, String> = match (method.as_str(), uri.path()) {
        ("GET", "/api/folder") => Ok(json!({"active_folder": tools::active_folder()})),
        ("POST", "/api/folder") => app.agent.set_workspace(&s("path")).map(|f| json!({"active_folder": f})),
        ("POST", "/api/folder/reset") => app.agent.set_workspace(&ws().join("workspace").to_string_lossy()).map(|f| json!({"active_folder": f})),
        ("POST", "/api/folder/pick") => {
            let script = "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
                if ($d.ShowDialog((New-Object System.Windows.Forms.Form -Property @{TopMost=$true})) -eq 'OK') { [Console]::OutputEncoding = [Text.Encoding]::UTF8; $d.SelectedPath }";
            match tools::run("powershell", &["-NoProfile", "-STA", "-Command", script], &ws(), 300).await {
                Ok((0, out)) if !out.trim().is_empty() => app.agent.set_workspace(out.trim()).map(|f| json!({"active_folder": f})),
                Ok((0, _)) => Ok(json!({"active_folder": tools::active_folder(), "cancelled": true})),
                Ok((_, out)) => Err(out),
                Err(e) => Err(e),
            }
        }
        ("GET", "/api/projects") => {
            let mut items = vec![json!({"name": "workspace (default)", "path": ws().join("workspace")})];
            let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
            let mut dirs: Vec<_> = std::fs::read_dir(std::path::Path::new(&home).join("Desktop")).into_iter().flatten().flatten()
                .filter(|e| e.path().is_dir()).collect();
            dirs.sort_by_key(|e| e.file_name());
            items.extend(dirs.iter().map(|e| json!({"name": e.file_name().to_string_lossy(), "path": e.path()})));
            Ok(json!({"projects": items, "active_folder": tools::active_folder()}))
        }
        ("GET", "/api/ctx") => Ok(json!({"ctx_size": ctx_size(&app).await})),
        ("POST", "/api/ctx") => {
            let ctx = p["ctx"].as_u64().unwrap_or(0) as usize;
            if !(4096..=1_048_576).contains(&ctx) {
                return fail(StatusCode::BAD_REQUEST, "ctx must be between 4096 and 1048576");
            }
            let root = ws().parent().map(|x| x.to_path_buf()).unwrap_or_else(ws);
            let sup = root.join("run_qwen4_supervisor.ps1");
            if !sup.exists() { return fail(StatusCode::BAD_REQUEST, "run_qwen4_supervisor.ps1 not found"); }
            let kill = "Get-CimInstance Win32_Process -Filter \"Name='powershell.exe'\" | Where-Object { $_.CommandLine -like '*run_qwen4_supervisor.ps1*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }; $p = Get-Process -Name llama-server -ErrorAction SilentlyContinue; if ($p) { $p | Stop-Process -Force -ErrorAction SilentlyContinue; $p | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue }; Start-Sleep -Seconds 2";
            let _ = tools::run("powershell", &["-NoProfile", "-Command", kill], &root, 15).await;
            let log_dir = ws().join("logs");
            let _ = std::fs::create_dir_all(&log_dir);
            let out_s = std::fs::File::create(log_dir.join("bg_supervisor_ctx.out.log"))
                .map(std::process::Stdio::from).unwrap_or_else(|_| std::process::Stdio::null());
            let err_s = std::fs::File::create(log_dir.join("bg_supervisor_ctx.err.log"))
                .map(std::process::Stdio::from).unwrap_or_else(|_| std::process::Stdio::null());
            let mut cmd = std::process::Command::new("powershell.exe");
            let ctx_str = ctx.to_string();
            let sup_str = sup.to_string_lossy().to_string();
            let args = vec!["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File", &sup_str, "-Port", "8079", "-SkipHash", "-SkipPreflightRam", "-FastBoot", "-CtxSize", &ctx_str];
            cmd.args(&args).current_dir(&root).stdout(out_s).stderr(err_s);
            #[cfg(windows)] {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
            }
            cmd.spawn().map(|_| json!({"ok": true, "ctx_size": ctx})).map_err(|er| er.to_string())
        }
        ("GET", "/api/metrics") => (|| -> Result<Value, String> {
            let db = app.db.lock().unwrap();
            let mut stmt = db.prepare(
                "SELECT effort, COUNT(*), ROUND(AVG(prompt_tokens),1), ROUND(AVG(completion_tokens),1), ROUND(AVG(thinking_tokens),1), ROUND(AVG(latency_ms),1) FROM turn_metrics GROUP BY effort"
            ).map_err(|e| e.to_string())?;
            let by_effort: Vec<Value> = stmt.query_map([], |r| Ok(json!({
                "effort": r.get::<_, String>(0)?,
                "turns": r.get::<_, i64>(1)?,
                "avg_prompt_tokens": r.get::<_, f64>(2)?,
                "avg_completion_tokens": r.get::<_, f64>(3)?,
                "avg_thinking_tokens": r.get::<_, f64>(4)?,
                "avg_latency_ms": r.get::<_, f64>(5)?,
            }))).map_err(|e| e.to_string())?.flatten().collect();
            Ok(json!({"by_effort": by_effort, "qee": app.qee.stats()}))
        })(),
        ("GET", "/api/plugins") => Ok(json!({"plugins": tools::registry()})),
        ("POST", "/api/plugins/install") => tools::install_plugin(&s("url"), p["install_deps"].as_bool().unwrap_or(true)).await,
        ("POST", "/api/plugins/remove") => tools::remove_plugin(&s("name")).await.map(|ok| json!({"removed": ok})),
        ("GET", "/sessions") => rows(&app, "SELECT id, created_at, title FROM sessions ORDER BY created_at DESC LIMIT 20", [], &["id", "created_at", "title"])
            .map(|r| json!({"sessions": r})).map_err(|e| e.to_string()),
        ("POST", "/ledger/update") => app.db.lock().unwrap().execute(
            "INSERT INTO tool_execution_ledger (tool_call_id, session_id, tool_name, args_json, state, result_text, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(tool_call_id) DO UPDATE SET state=excluded.state, result_text=excluded.result_text, updated_at=excluded.updated_at",
            params![s("tool_call_id"), s("session_id"), s("tool_name"), redact(&p["args"].to_string()), s("state"), redact(&s("result_text")), now()])
            .map(|_| json!({"ok": true})).map_err(|e| e.to_string()),
        ("POST", "/ledger/check") => rows(&app, "SELECT state, result_text FROM tool_execution_ledger WHERE tool_call_id = ?1 AND session_id = ?2",
            params![s("tool_call_id"), s("session_id")], &["state", "result_text"])
            .map(|r| json!({"entry": r.first()})).map_err(|e| e.to_string()),
        _ => return fail(StatusCode::NOT_FOUND, "not found"),
    };
    match result { Ok(v) => Json(v).into_response(), Err(e) => fail(StatusCode::BAD_REQUEST, e) }
}

async fn http_mcp(State(app): S, headers: HeaderMap, Json(req): Json<Value>) -> Response {
    // auto-approve is for the same-origin WebUI; `guard` keeps other websites out
    let sid = headers.get("x-session-id").and_then(|v| v.to_str().ok()).unwrap_or("webui");
    match app.qee.dispatch(sid, &req).await { Some(r) => Json(r).into_response(), None => StatusCode::ACCEPTED.into_response() }
}

async fn qee_stats(State(app): S) -> Response { Json(app.qee.stats()).into_response() }

async fn health(State(app): S) -> Response {
    let up = async { app.http.get(format!("{}/health", app.upstream)).send().await?.error_for_status()?.json::<Value>().await };
    match up.await {
        Ok(u) => Json(json!({"proxy": "ok", "upstream": u, "ctx_size": ctx_size(&app).await})).into_response(),
        Err(e) => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"proxy": "ok", "upstream_error": e.to_string()}))).into_response(),
    }
}

async fn forward(State(app): S, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let uri_path = parts.uri.path();
    if parts.method == Method::GET && !uri_path.starts_with("/v1/") && !uri_path.starts_with("/api/") {
        if let Some(resp) = crate::desktop_api::try_serve_dist(uri_path) {
            return resp;
        }
    }
    let path = parts.uri.path_and_query().map_or("/", |p| p.as_str());
    let Ok(body) = axum::body::to_bytes(body, 100 << 20).await else { return fail(StatusCode::PAYLOAD_TOO_LARGE, "body too large") };
    let mut r = app.http.request(parts.method.clone(), format!("{}{path}", app.upstream)).body(body);
    for k in [header::CONTENT_TYPE, header::ACCEPT, header::AUTHORIZATION] {
        if let Some(v) = parts.headers.get(&k) { r = r.header(k, v); }
    }
    let r = match r.send().await { Ok(r) => r, Err(e) => return fail(StatusCode::BAD_GATEWAY, e) };
    if !matches!(parts.uri.path(), "/" | "/index.html") || !r.status().is_success() { return pass(r); }
    let mut html = r.text().await.unwrap_or_default();
    let at = html.rfind("</body>").unwrap_or(html.len());
    html.insert_str(at, ADDON);
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], html).into_response()
}

async fn service_worker() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/javascript"), (header::CACHE_CONTROL, "no-store")],
     "self.addEventListener('install',()=>self.skipWaiting());self.addEventListener('activate',e=>e.waitUntil(\
      caches.keys().then(ks=>Promise.all(ks.map(k=>caches.delete(k)))).then(()=>self.registration.unregister())\
      .then(()=>self.clients.matchAll()).then(cs=>cs.forEach(c=>c.navigate(c.url)))));")
}

fn local(headers: &HeaderMap, port: u16) -> bool {
    let ok = |h: &str| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}");
    let ok_origin = |o: &str| {
        o.strip_prefix("http://").is_some_and(ok)
            || o == "http://tauri.localhost"
            || o == "https://tauri.localhost"
            || o == "tauri://localhost"
    };
    let get = |k| headers.get(k).map(|v: &axum::http::HeaderValue| v.to_str().unwrap_or(""));
    get(header::HOST).is_some_and(ok) && get(header::ORIGIN).is_none_or(ok_origin)
}

/// This server can run shell commands: refuse other origins (CSRF) and foreign Host names (DNS rebinding).
async fn guard(State(port): State<u16>, req: Request, next: Next) -> Response {
    if !local(req.headers(), port) { return fail(StatusCode::FORBIDDEN, "cross-origin request refused"); }
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let mut response = if req.method() == axum::http::Method::OPTIONS {
        axum::http::Response::builder()
            .status(StatusCode::NO_CONTENT)
            .body(axum::body::Body::empty())
            .unwrap()
    } else {
        next.run(req).await
    };
    if let Some(orig) = origin {
        if let Ok(hv) = axum::http::HeaderValue::from_str(&orig) {
            response.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, hv);
            response.headers_mut().insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                axum::http::HeaderValue::from_static("GET, POST, PATCH, DELETE, OPTIONS"),
            );
            response.headers_mut().insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                axum::http::HeaderValue::from_static("Content-Type"),
            );
            response.headers_mut().insert(header::VARY, axum::http::HeaderValue::from_static("Origin"));
        }
    }
    // Keep Forge itself out of third-party frames while allowing its web preview to frame other sites.
    response.headers_mut().insert(header::X_FRAME_OPTIONS, axum::http::HeaderValue::from_static("DENY"));
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, axum::http::HeaderValue::from_static("frame-ancestors 'none'"));
    response
}

fn open_db(path: &std::path::Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_secs(30))?;
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
        CREATE TABLE IF NOT EXISTS sessions (id TEXT PRIMARY KEY, created_at REAL, title TEXT);
        CREATE TABLE IF NOT EXISTS messages (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, role TEXT NOT NULL,
            content TEXT, tool_calls_json TEXT, tool_call_id TEXT, created_at REAL);
        CREATE TABLE IF NOT EXISTS message_images (message_id INTEGER PRIMARY KEY, session_id TEXT NOT NULL, images_json TEXT NOT NULL);
        CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(session_id, role, content, content='messages', content_rowid='id');
        CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
            INSERT INTO messages_fts(rowid, session_id, role, content) VALUES (new.id, new.session_id, new.role, coalesce(new.content,''));
        END;
        CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
            INSERT INTO messages_fts(messages_fts, rowid, session_id, role, content)
            VALUES ('delete', old.id, old.session_id, old.role, coalesce(old.content,''));
        END;
        CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE OF content, role, session_id ON messages BEGIN
            INSERT INTO messages_fts(messages_fts, rowid, session_id, role, content)
            VALUES ('delete', old.id, old.session_id, old.role, coalesce(old.content,''));
            INSERT INTO messages_fts(rowid, session_id, role, content)
            VALUES (new.id, new.session_id, new.role, coalesce(new.content,''));
        END;
        CREATE TABLE IF NOT EXISTS seen (session_id TEXT, hash TEXT, PRIMARY KEY (session_id, hash)) WITHOUT ROWID;
        CREATE TABLE IF NOT EXISTS prefix_summaries (hash TEXT PRIMARY KEY, summary TEXT NOT NULL, created_at REAL);
        CREATE TABLE IF NOT EXISTS tool_execution_ledger (tool_call_id TEXT PRIMARY KEY, session_id TEXT NOT NULL, tool_name TEXT NOT NULL,
            args_json TEXT NOT NULL, state TEXT NOT NULL, result_text TEXT, updated_at REAL);
        CREATE TABLE IF NOT EXISTS turn_metrics (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, effort TEXT NOT NULL,
            reasoning_budget INTEGER NOT NULL, max_tokens INTEGER NOT NULL, prompt_tokens INTEGER NOT NULL,
            completion_tokens INTEGER NOT NULL, thinking_tokens INTEGER NOT NULL, latency_ms INTEGER NOT NULL, created_at REAL NOT NULL);
        CREATE TABLE IF NOT EXISTS thinking_steps (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, turn_id TEXT NOT NULL,
            step_index INTEGER NOT NULL, kind TEXT NOT NULL, title TEXT NOT NULL, raw_content TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'done', started_at REAL NOT NULL, ended_at REAL);
        CREATE TABLE IF NOT EXISTS file_snapshots (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, turn_id TEXT NOT NULL,
            path TEXT NOT NULL, existed INTEGER NOT NULL, original_bytes BLOB NOT NULL, sha256 TEXT NOT NULL, created_at REAL NOT NULL);
        CREATE TABLE IF NOT EXISTS artifacts (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, turn_id TEXT NOT NULL,
            title TEXT NOT NULL, kind TEXT NOT NULL, path TEXT, content TEXT NOT NULL, created_at REAL NOT NULL);
        CREATE TABLE IF NOT EXISTS agent_runs (turn_id TEXT PRIMARY KEY, session_id TEXT NOT NULL, mode TEXT NOT NULL,
            status TEXT NOT NULL, plan_json TEXT NOT NULL DEFAULT '[]', updated_at REAL NOT NULL);
        CREATE TABLE IF NOT EXISTS ui_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);")?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        db.execute_batch("INSERT INTO messages_fts(messages_fts) VALUES('rebuild'); PRAGMA user_version=1;")?;
    }
    crate::jobs_db::init(&db)?;
    Ok(db)
}

pub async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    for d in ["workspace", "conversations", "tool_outputs", "plugins"] { std::fs::create_dir_all(ws().join(d))?; }
    let port: u16 = std::env::var("PROXY_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);
    let upstream = std::env::var("LLAMA_UPSTREAM").unwrap_or_else(|_| "http://127.0.0.1:8079".into());
    let qee = crate::qee::Qee::init()?;
    tokio::spawn({ let q = qee.clone(); async move { q.warmup().await; } });
    if let Ok(hub) = crate::browser_hub::BrowserRpcHub::start().await {
        println!("[qwen4 browser rpc] {}", hub.rpc_url);
    }
    let app = Arc::new(App {
        db: Arc::new(Mutex::new(open_db(&ws().join("conversations/conversations.db"))?)),
        http: reqwest::Client::builder().no_proxy().build()?,
        upstream,
        qee,
        agent: Arc::new(crate::agent::AgentHub::new()),
    });
    let mut router = Router::new()
        .route("/v1/chat/completions", post(chat)).route("/chat/completions", post(chat))
        .route("/compact", post(compact_now)).route("/search", get(search)).route("/health", get(health))
        .route("/qee/stats", get(qee_stats))
        .route("/mcp", post(http_mcp)).route("/service-worker.js", get(service_worker))
        .route("/api/workspace/changes", get(crate::desktop_api::workspace_changes))
        .route("/api/browser/open", post(crate::desktop_api::browser_open))
        .route("/api/browser/visit", post(crate::desktop_api::browser_visit))
        .route("/api/browser/pane", post(crate::desktop_api::browser_pane))
        .route("/api/browser/stream", get(crate::desktop_api::browser_stream))
        .route("/api/resume/master", get(crate::desktop_api::resume_master_get).post(crate::desktop_api::resume_master_save))
        .route("/api/resume/import", post(crate::desktop_api::resume_import))
        .route("/api/resume/score", post(crate::desktop_api::resume_score))
        .route("/api/resume/export", post(crate::desktop_api::resume_export))
        .route("/api/jobs/list", get(crate::desktop_api::jobs_list))
        .route("/api/jobs/check", post(crate::desktop_api::jobs_check))
        .route("/api/jobs/log", post(crate::desktop_api::jobs_log))
        .route("/api/jobs/status", post(crate::desktop_api::jobs_status))
        .route("/api/jobs/export.csv", get(crate::desktop_api::jobs_export_csv))
        .route("/api/projects/list", get(crate::desktop_api::projects_list))
        .route("/api/projects/sync", post(crate::desktop_api::projects_sync))
        .route("/api/ideas/list", get(crate::desktop_api::ideas_list))
        .route("/api/ideas/generate", post(crate::desktop_api::ideas_generate))
        .route("/api/profile/settings", get(crate::desktop_api::profile_settings_get).post(crate::desktop_api::profile_settings_set))
        .route("/api/documents/extract", post(crate::desktop_api::document_extract))
        .route("/api/agent/run", post(crate::desktop_api::agent_run))
        .route("/api/agent/stream", get(crate::desktop_api::agent_stream))
        .route("/api/agent/approve", post(crate::desktop_api::agent_approve))
        .route("/api/agent/cancel", post(crate::desktop_api::agent_cancel))
        .route("/api/ui/session", get(crate::desktop_api::ui_session_get).post(crate::desktop_api::ui_session_set))
        .route("/api/sessions", get(crate::desktop_api::list_sessions).post(crate::desktop_api::create_session))
        .route("/api/sessions/{id}", get(crate::desktop_api::get_session).delete(crate::desktop_api::delete_session))
        .route("/api/sessions/{id}/messages/{mid}", axum::routing::delete(crate::desktop_api::delete_message).patch(crate::desktop_api::edit_message))
        .route("/api/files/tree", get(crate::desktop_api::file_tree))
        .route("/api/files/read", get(crate::desktop_api::file_read))
        .route("/api/files/save", post(crate::desktop_api::file_save))
        .route("/api/snapshots/undo_turn", post(crate::desktop_api::undo_turn))
        .route("/api/snapshots/revert_file", post(crate::desktop_api::revert_file))
        .route("/api/artifacts/{id}", get(crate::desktop_api::get_artifact))
        .route("/api/telemetry", get(crate::desktop_api::telemetry))
        .route("/api/models", get(crate::desktop_api::list_models))
        .route("/api/models/switch", post(crate::desktop_api::switch_model))
        .route("/api/mcp/servers", get(crate::desktop_api::mcp_servers))
        .route("/api/skills", get(crate::desktop_api::list_skills))
        .route("/api/engine/status", get(crate::desktop_api::engine_status))
        .route("/api/engine/start", post(crate::desktop_api::engine_start))
        .route("/api/engine/stop", post(crate::desktop_api::engine_stop));
    for p in ["/api/folder", "/api/folder/reset", "/api/folder/pick", "/api/projects", "/api/ctx", "/api/metrics", "/api/plugins", "/api/plugins/install",
        "/api/plugins/remove", "/sessions", "/ledger/update", "/ledger/check"] {
        router = router.route(p, get(api).post(api));
    }
    let router = router.fallback(forward).with_state(app.clone())
        .layer(DefaultBodyLimit::max(100 << 20)) // the 2 MB default would reject images and long histories
        .layer(middleware::from_fn_with_state(port, guard));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    // Recover turns left running by a previous process after the listener is owned.
    {
        let mut db = app.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute("INSERT INTO messages(session_id, role, content, created_at)
            SELECT session_id, 'assistant', 'The previous run was interrupted when Forge stopped. Review the workspace before continuing.', unixepoch('now')
            FROM agent_runs WHERE status='running'", [])?;
        tx.execute("UPDATE agent_runs SET status='interrupted', updated_at=unixepoch('now') WHERE status='running'", [])?;
        tx.commit()?;
    }
    println!("[qwen4 proxy] http://127.0.0.1:{port}");
    axum::serve(listener, router).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn message_search_tracks_edits_and_deletes() {
        let db = open_db(std::path::Path::new(":memory:")).unwrap();
        db.execute("INSERT INTO messages(session_id, role, content) VALUES ('s','user','originalword')", []).unwrap();
        db.execute("UPDATE messages SET content='replacementword' WHERE id=1", []).unwrap();
        let count = |term: &str| -> i64 {
            db.query_row("SELECT count(*) FROM messages_fts WHERE messages_fts MATCH ?1", [term], |r| r.get(0)).unwrap()
        };
        assert_eq!(count("originalword"), 0);
        assert_eq!(count("replacementword"), 1);
        db.execute("DELETE FROM messages WHERE id=1", []).unwrap();
        assert_eq!(count("replacementword"), 0);
    }
    fn m(r: &str) -> Value { json!({"role": r, "content": r}) }
    #[test]
    fn compaction_keeps_template_valid() {
        let h = [m("user"), m("assistant"), m("tool"), m("assistant"), m("tool"), m("tool"), m("tool")];
        let cut = split_at(&h, 2);
        assert_eq!(role(&h[cut]), "assistant");
        let out = assemble(&[m("system")], "s", &h, cut);
        assert_eq!(out.iter().filter(|x| role(x) == "system").count(), 1);
        assert_eq!(role(&out[1]), "user"); // preserved from the summarized part
    }
    #[test]
    fn blocks_foreign_origins() {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, "127.0.0.1:8080".parse().unwrap());
        assert!(local(&h, 8080));
        h.insert(header::ORIGIN, "https://evil.example".parse().unwrap());
        assert!(!local(&h, 8080));
        h.remove(header::ORIGIN);
        h.insert(header::HOST, "evil.example:8080".parse().unwrap());
        assert!(!local(&h, 8080));
    }
    #[test]
    fn decode_guard_routes_fast_and_thinking() {
        let mut fast = json!({});
        let (e_fast, rb_fast, mt_fast) = apply_decode_health_guard(&mut fast, &[json!({"role": "user", "content": "fix typo in README"})]);
        assert_eq!((e_fast, rb_fast, mt_fast), ("none", 0, 2048));
        assert_eq!(fast["reasoning_budget"], 0);
        assert_eq!(fast["presence_penalty"], 1.5);
        assert_eq!(fast["chat_template_kwargs"]["enable_thinking"], false);

        let mut with_tools = json!({"tools": [{"type": "function", "function": {"name": "write_file"}}], "max_tokens": 4096});
        let (e_tools, rb_tools, mt_tools) = apply_decode_health_guard(&mut with_tools, &[json!({"role": "user", "content": "refactor the proxy architecture"})]);
        assert_eq!((e_tools, rb_tools), ("high", 4096));
        assert!(mt_tools >= rb_tools + 8192);

        let mut med = json!({});
        let (e_med, rb_med, _) = apply_decode_health_guard(&mut med, &[json!({"role": "user", "content": "debug why cache misses"})]);
        assert_eq!((e_med, rb_med), ("medium", 1536));
        assert_eq!(med["chat_template_kwargs"]["enable_thinking"], true);

        let mut deep = json!({});
        let (e_high, rb_high, _) = apply_decode_health_guard(&mut deep, &[json!({"role": "user", "content": "refactor the proxy architecture"})]);
        assert_eq!((e_high, rb_high), ("high", 4096));
        assert_eq!(deep["chat_template_kwargs"]["enable_thinking"], true);
        assert_eq!(deep["temperature"], 1.0);

        let mut forced = json!({"reasoning_effort": "low", "max_tokens": 900});
        let (e_low, rb_low, mt_low) = apply_decode_health_guard(&mut forced, &[json!({"role": "user", "content": "hi"})]);
        assert_eq!((e_low, rb_low, mt_low), ("low", 512, 900));
        assert!(forced.get("reasoning_effort").is_none());
    }
    #[test]
    fn adaptive_budget_tunes_from_history() {
        let db = open_db(std::path::Path::new(":memory:")).unwrap();
        assert_eq!(adaptive_budget_for_effort(&db, "medium", 1536), 1536);
        for _ in 0..5 {
            db.execute("INSERT INTO turn_metrics(session_id,effort,reasoning_budget,max_tokens,prompt_tokens,completion_tokens,thinking_tokens,latency_ms,created_at) VALUES ('s','medium',1536,3072,100,300,200,500,1.0)", []).unwrap();
        }
        assert_eq!(adaptive_budget_for_effort(&db, "medium", 1536), 270);
    }
    #[test]
    fn measures_thinking_tokens_from_usage_or_content() {
        assert_eq!(measure_thinking_tokens(&json!({"usage": {"completion_tokens_details": {"reasoning_tokens": 128}}})), 128);
        assert_eq!(measure_thinking_tokens(&json!({"choices": [{"message": {"reasoning_content": "abcdefgh"}}]})), 2);
        assert_eq!(measure_thinking_tokens(&json!({"choices": [{"message": {"content": "<think>12345678</think>ok"}}]})), 2);
        assert_eq!(measure_thinking_tokens(&json!({"choices": [{"message": {"content": "ok"}}]})), 0);
    }
    #[test]
    fn repairs_dropped_opening_tool_call_tag() {
        let mut res = json!({
            "choices": [{
                "finish_reason": "stop",
                "message": {
                    "role": "assistant",
                    "content": "{\"name\": \"read_file\", \"arguments\": {\"path\": \"src/main.rs\"}}</tool_call>"
                }
            }]
        });
        repair_tool_calls(&mut res);
        assert_eq!(res["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(res["choices"][0]["message"]["tool_calls"][0]["function"]["name"], "read_file");
        assert_eq!(res["choices"][0]["message"]["content"], Value::Null);
    }
}

