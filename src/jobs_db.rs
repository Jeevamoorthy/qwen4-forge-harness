//! SQLite database and pacing helpers for the job-search assistant.
use crate::tools::ws;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_COUNTRY_FLOORS: &str =
    r#"{"IN":6.0,"REMOTE_FOREIGN":10.0,"US":50.0,"UK":32.0,"EU":32.0,"SG":26.0,"AU":33.0,"CA":31.0,"AE":20.0}"#;
const DEFAULT_FX_RATES: &str =
    r#"{"INR":1,"USD":84,"EUR":91,"GBP":106,"SGD":62,"AUD":55,"CAD":61,"AED":22.9}"#;
const SEVEN_DAYS_SEC: f64 = 7.0 * 86_400.0;
const ONE_HOUR_SEC: f64 = 3_600.0;

fn now_sec() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn jitter_sec(min_sec: f64, max_sec: f64) -> f64 {
    let lo = min_sec.max(0.0);
    let hi = max_sec.max(lo);
    let span = hi - lo;
    if span <= f64::EPSILON {
        return lo;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as f64)
        .unwrap_or(0.0);
    let frac = (nanos % 1_000_000.0) / 1_000_000.0;
    lo + frac * span
}

fn parse_json_or_default(s: Option<String>, fallback: Value) -> Value {
    s.and_then(|v| serde_json::from_str::<Value>(&v).ok())
        .unwrap_or(fallback)
}

fn val_to_json_str(v: &Value, default_str: &str) -> String {
    if v.is_null() {
        default_str.to_string()
    } else if let Some(s) = v.as_str() {
        if serde_json::from_str::<Value>(s).is_ok() {
            s.to_string()
        } else {
            default_str.to_string()
        }
    } else {
        v.to_string()
    }
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn md_escape(s: &str) -> String {
    s.replace('|', "\\|").replace(['\r', '\n'], " ")
}

fn setting_f64(conn: &Connection, key: &str, default: f64) -> f64 {
    conn.query_row(
        "SELECT value FROM profile_settings WHERE key = ?1",
        params![key],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .and_then(|s| s.trim().parse::<f64>().ok())
    .unwrap_or(default)
}

fn setting_json(conn: &Connection, key: &str, default_raw: &str) -> Value {
    let raw = conn
        .query_row(
            "SELECT value FROM profile_settings WHERE key = ?1",
            params![key],
            |row| row.get::<_, String>(0),
        )
        .ok()
        .unwrap_or_else(|| default_raw.to_string());
    serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::from_str(default_raw).unwrap_or(json!({})))
}

pub fn init(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS profile_settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL,
            updated_at REAL NOT NULL
        );

        CREATE TABLE IF NOT EXISTS projects (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source TEXT NOT NULL,
            name TEXT NOT NULL UNIQUE,
            repo_url TEXT,
            live_url TEXT,
            description TEXT,
            readme_summary TEXT,
            tech_stack_json TEXT,
            stars INTEGER DEFAULT 0,
            updated_at REAL NOT NULL,
            highlights_json TEXT
        );

        CREATE TABLE IF NOT EXISTS resume_versions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            template TEXT NOT NULL,
            target_role TEXT,
            target_company TEXT,
            data_json TEXT NOT NULL,
            pdf_path TEXT,
            ats_score INTEGER DEFAULT 0,
            created_at REAL NOT NULL
        );

        CREATE TABLE IF NOT EXISTS applications (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            job_url TEXT UNIQUE,
            external_id TEXT,
            company TEXT NOT NULL,
            role TEXT NOT NULL,
            platform TEXT,
            salary_raw TEXT,
            salary_inr_lpa REAL,
            salary_undisclosed INTEGER DEFAULT 0,
            country TEXT DEFAULT 'IN',
            location TEXT,
            experience_req TEXT,
            status TEXT NOT NULL DEFAULT 'queued',
            skip_reason TEXT,
            resume_version_id INTEGER,
            note_text TEXT,
            match_score INTEGER DEFAULT 0,
            missing_skills_json TEXT,
            applied_at REAL,
            follow_up_at REAL,
            updated_at REAL NOT NULL
        );

        CREATE TABLE IF NOT EXISTS jd_skill_gaps (
            skill TEXT PRIMARY KEY,
            count INTEGER NOT NULL DEFAULT 1,
            last_seen_at REAL NOT NULL,
            example_roles_json TEXT
        );

        CREATE TABLE IF NOT EXISTS project_ideas (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL UNIQUE,
            problem TEXT,
            target_skills_json TEXT,
            tech_stack_json TEXT,
            mvp_steps_json TEXT,
            resume_bullet_preview TEXT,
            priority_score INTEGER DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'new',
            created_at REAL NOT NULL
        );

        CREATE TABLE IF NOT EXISTS rate_limits (
            site TEXT PRIMARY KEY,
            last_action_at REAL NOT NULL DEFAULT 0,
            actions_this_hour INTEGER NOT NULL DEFAULT 0,
            window_start REAL NOT NULL DEFAULT 0,
            cooldown_until REAL NOT NULL DEFAULT 0
        );
        ",
    )?;

    let ts = now_sec();
    let defaults: [(&str, &str); 10] = [
        ("github_url", ""),
        ("linkedin_url", ""),
        ("default_resume_pdf", ""),
        ("india_salary_floor_lpa", "6.0"),
        ("foreign_remote_floor_lpa", "10.0"),
        ("cadence_min_sec", "60"),
        ("cadence_max_sec", "110"),
        ("session_soft_cap", "10"),
        ("country_salary_floors_json", DEFAULT_COUNTRY_FLOORS),
        ("fx_rates_inr_json", DEFAULT_FX_RATES),
    ];

    for (k, v) in defaults {
        conn.execute(
            "INSERT OR IGNORE INTO profile_settings(key, value, updated_at) VALUES (?1, ?2, ?3)",
            params![k, v, ts],
        )?;
    }

    Ok(())
}

pub fn get_settings(conn: &Connection) -> Value {
    let mut map = Map::new();
    let Ok(mut stmt) = conn.prepare("SELECT key, value FROM profile_settings ORDER BY key") else {
        return Value::Object(map);
    };
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    });
    if let Ok(iter) = rows {
        for item in iter.flatten() {
            map.insert(item.0, Value::String(item.1));
        }
    }
    Value::Object(map)
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO profile_settings(key, value, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        params![key, value, now_sec()],
    )?;
    Ok(())
}

/// Parses a salary string into equivalent INR LPA and reports monthly/annual ambiguity.
pub fn parse_salary_inr_lpa(raw: &str, fx: &Value) -> (Option<f64>, bool) {
    let s = raw.trim();
    if s.is_empty() {
        return (None, false);
    }
    let lower = s.to_lowercase();
    if lower.contains("undisclosed")
        || lower.contains("not disclosed")
        || lower.contains("competitive")
        || lower == "n/a"
        || lower == "na"
    {
        return (None, false);
    }

    let rate_for = |code: &str, fallback: f64| -> f64 {
        fx.get(code).and_then(Value::as_f64).unwrap_or(fallback)
    };

    let (currency, fx_rate) = if s.contains('₹') || lower.contains("inr") || lower.contains("rs.") || lower.contains("rs ") || lower.contains("lpa") || lower.contains("lakh") {
        ("INR", rate_for("INR", 1.0))
    } else if s.contains('£') || lower.contains("gbp") {
        ("GBP", rate_for("GBP", 106.0))
    } else if s.contains('€') || lower.contains("eur") {
        ("EUR", rate_for("EUR", 91.0))
    } else if lower.contains("sgd") || lower.contains("s$") {
        ("SGD", rate_for("SGD", 62.0))
    } else if lower.contains("aud") || lower.contains("a$") {
        ("AUD", rate_for("AUD", 55.0))
    } else if lower.contains("cad") || lower.contains("c$") {
        ("CAD", rate_for("CAD", 61.0))
    } else if lower.contains("aed") {
        ("AED", rate_for("AED", 22.9))
    } else if s.contains('$') || lower.contains("usd") {
        ("USD", rate_for("USD", 84.0))
    } else {
        ("INR", rate_for("INR", 1.0))
    };

    let is_monthly = lower.contains("/mo")
        || lower.contains("per month")
        || lower.contains("monthly")
        || lower.contains("p.m")
        || lower.contains("/month");
    let is_annual = lower.contains("/yr")
        || lower.contains("per year")
        || lower.contains("yearly")
        || lower.contains("annual")
        || lower.contains("p.a")
        || lower.contains("lpa")
        || lower.contains("per annum");

    let num_re = Regex::new(r"(\d[\d,]*(?:\.\d+)?)\s*([kKlL])?").expect("valid salary regex");
    let mut vals: Vec<f64> = Vec::new();
    for cap in num_re.captures_iter(s) {
        let num_str = cap[1].replace(',', "");
        let Ok(mut v) = num_str.parse::<f64>() else {
            continue;
        };
        if let Some(suf) = cap.get(2) {
            match suf.as_str() {
                "k" | "K" => v *= 1_000.0,
                "l" | "L" => v *= 100_000.0,
                _ => {}
            }
        }
        vals.push(v);
        if vals.len() == 2 {
            break;
        }
    }

    if vals.is_empty() {
        return (None, false);
    }

    let base = if vals.len() >= 2 && vals[1] >= vals[0] {
        // Handle shorthand like "6-10 LPA" where the first value has no suffix.
        let mut a = vals[0];
        let b = vals[1];
        if lower.contains("lpa") || lower.contains("lakh") {
            if a >= 100_000.0 {
                a /= 100_000.0;
            }
            let b_lpa = if b >= 100_000.0 { b / 100_000.0 } else { b };
            return (Some(((a + b_lpa) / 2.0) * fx_rate), is_monthly && !is_annual);
        }
        if a < 1_000.0 && b >= 1_000.0 {
            a *= 1_000.0;
        }
        (a + b) / 2.0
    } else {
        vals[0]
    };

    if currency == "INR" && (lower.contains("lpa") || lower.contains("lakh")) {
        let lpa = if base >= 100_000.0 { base / 100_000.0 } else { base };
        return (Some(lpa), is_monthly && !is_annual);
    }

    // Detect ambiguous unitless monthly-looking figures (e.g. "$2,500" or "₹50,000").
    let ambiguous = if is_monthly {
        true
    } else if !is_annual {
        (currency == "INR" && base >= 10_000.0 && base < 150_000.0)
            || (currency != "INR" && base >= 500.0 && base < 8_000.0)
    } else {
        false
    };

    let annual_currency_amount = if is_monthly { base * 12.0 } else { base };
    let inr_annual = annual_currency_amount * fx_rate;
    let lpa = if inr_annual < 500.0 && currency == "INR" && !is_monthly {
        // Likely bare LPA number such as "8" or "6.5"
        inr_annual
    } else {
        inr_annual / 100_000.0
    };

    (Some((lpa * 100.0).round() / 100.0), ambiguous)
}

fn log_skill_gaps(conn: &Connection, skills: &[String], role: &str) -> usize {
    let ts = now_sec();
    let mut logged = 0;
    for raw in skills {
        let skill = raw.trim().to_lowercase();
        if skill.is_empty() {
            continue;
        }
        let existing: Option<(i64, Option<String>)> = conn
            .query_row(
                "SELECT count, example_roles_json FROM jd_skill_gaps WHERE skill = ?1",
                params![&skill],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .unwrap_or(None);

        if let Some((count, roles_json)) = existing {
            let mut roles: Vec<String> = roles_json
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            if !role.trim().is_empty() && !roles.iter().any(|r| r.eq_ignore_ascii_case(role.trim())) {
                if roles.len() < 8 {
                    roles.push(role.trim().to_string());
                }
            }
            let _ = conn.execute(
                "UPDATE jd_skill_gaps SET count = ?1, last_seen_at = ?2, example_roles_json = ?3 WHERE skill = ?4",
                params![count + 1, ts, json!(roles).to_string(), &skill],
            );
        } else {
            let roles = if role.trim().is_empty() {
                vec![]
            } else {
                vec![role.trim().to_string()]
            };
            let _ = conn.execute(
                "INSERT INTO jd_skill_gaps(skill, count, last_seen_at, example_roles_json) VALUES (?1, 1, ?2, ?3)",
                params![&skill, ts, json!(roles).to_string()],
            );
        }
        logged += 1;
    }
    logged
}

fn check_experience_requirement(text: &str) -> Option<String> {
    let re = Regex::new(r"(?i)(\d+)\s*\+?\s*(?:to\s*\d+\s*|-\s*\d+\s*)?(?:years?|yrs?)")
        .expect("valid exp regex");
    for cap in re.captures_iter(text) {
        if let Ok(years) = cap[1].parse::<u32>() {
            if years >= 2 {
                return Some(format!("Experience requirement too high: {}", cap[0].trim()));
            }
        }
    }
    None
}

fn check_location_restriction(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let blocked = [
        ("us only", "Location restricted: US only"),
        ("u.s. only", "Location restricted: US only"),
        ("usa only", "Location restricted: US only"),
        ("eu only", "Location restricted: EU only"),
        ("europe only", "Location restricted: EU only"),
        ("uk only", "Location restricted: UK only"),
        ("no remote india", "Location restricted: no remote India"),
        ("not hiring in india", "Location restricted: not hiring in India"),
        ("citizenship required", "Eligibility restricted: citizenship required"),
        ("us citizen", "Eligibility restricted: US citizen required"),
        ("security clearance", "Eligibility restricted: security clearance required"),
        ("visa sponsorship not provided", "Eligibility restricted: visa sponsorship not provided"),
        ("no visa sponsorship", "Eligibility restricted: no visa sponsorship"),
    ];
    for (needle, reason) in blocked {
        if lower.contains(needle) {
            return Some(reason.to_string());
        }
    }
    None
}

pub fn check_eligibility(conn: &Connection, input: &Value) -> Value {
    let mut reasons: Vec<String> = Vec::new();
    let job_url = input["job_url"].as_str().map(str::trim).unwrap_or("");
    let external_id = input["external_id"].as_str().map(str::trim).unwrap_or("");
    let company = input["company"].as_str().map(str::trim).unwrap_or("");
    let role = input["role"].as_str().map(str::trim).unwrap_or("");
    let country = input["country"]
        .as_str()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "IN".to_string());
    let location = input["location"].as_str().unwrap_or("");
    let exp_req = input["experience_req"].as_str().unwrap_or("");
    let policy_text = format!(
        "{} {} {}",
        location,
        input["description"].as_str().unwrap_or(""),
        input["remote_policy"].as_str().unwrap_or("")
    );
    let allow_experienced = input["allow_experienced"].as_bool().unwrap_or(false);
    let is_remote = input["remote"].as_bool().unwrap_or(false)
        || location.to_lowercase().contains("remote")
        || country == "REMOTE_FOREIGN";

    // 1. Deduplication check
    let mut duplicate_id: Option<i64> = None;
    if !job_url.is_empty() {
        duplicate_id = conn
            .query_row(
                "SELECT id FROM applications WHERE job_url = ?1 LIMIT 1",
                params![job_url],
                |row| row.get(0),
            )
            .optional()
            .unwrap_or(None);
    }
    if duplicate_id.is_none() && !external_id.is_empty() {
        duplicate_id = conn
            .query_row(
                "SELECT id FROM applications WHERE external_id = ?1 LIMIT 1",
                params![external_id],
                |row| row.get(0),
            )
            .optional()
            .unwrap_or(None);
    }
    if duplicate_id.is_none() && !company.is_empty() && !role.is_empty() {
        duplicate_id = conn
            .query_row(
                "SELECT id FROM applications WHERE lower(company) = lower(?1) AND lower(role) = lower(?2) LIMIT 1",
                params![company, role],
                |row| row.get(0),
            )
            .optional()
            .unwrap_or(None);
    }
    let duplicate = duplicate_id.is_some();
    if duplicate {
        reasons.push("Duplicate application already exists".to_string());
    }

    // 2. Experience requirement check
    if !allow_experienced {
        if let Some(msg) = check_experience_requirement(exp_req) {
            reasons.push(msg);
        }
    }

    // 3. Location / remote policy check
    if let Some(msg) = check_location_restriction(&policy_text) {
        reasons.push(msg);
    }

    // 4. Country-aware salary floor check
    let fx = setting_json(conn, "fx_rates_inr_json", DEFAULT_FX_RATES);
    let floors = setting_json(conn, "country_salary_floors_json", DEFAULT_COUNTRY_FLOORS);
    let india_floor = setting_f64(conn, "india_salary_floor_lpa", 6.0);
    let foreign_remote_floor = setting_f64(conn, "foreign_remote_floor_lpa", 10.0);

    let salary_floor_lpa = if country == "IN" {
        india_floor
    } else if country == "REMOTE_FOREIGN" || is_remote {
        foreign_remote_floor
    } else {
        floors
            .get(&country)
            .and_then(Value::as_f64)
            .unwrap_or(foreign_remote_floor)
    };

    let salary_raw = input["salary_raw"].as_str().unwrap_or("");
    let (parsed_lpa, salary_ambiguous) = if let Some(explicit) = input["salary_inr_lpa"].as_f64() {
        (Some(explicit), false)
    } else {
        parse_salary_inr_lpa(salary_raw, &fx)
    };

    if let Some(lpa) = parsed_lpa {
        if lpa + 1e-6 < salary_floor_lpa {
            reasons.push(format!(
                "Salary below floor: {:.2} LPA < {:.2} LPA ({})",
                lpa, salary_floor_lpa, country
            ));
        }
    }

    // 5. Log missing skills into jd_skill_gaps
    let missing_skills: Vec<String> = input["missing_skills"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let missing_skills_logged = log_skill_gaps(conn, &missing_skills, role);

    json!({
        "eligible": reasons.is_empty(),
        "reasons": reasons,
        "duplicate": duplicate,
        "duplicate_id": duplicate_id,
        "salary_inr_lpa": parsed_lpa,
        "salary_floor_lpa": salary_floor_lpa,
        "salary_ambiguous": salary_ambiguous,
        "country": country,
        "missing_skills_logged": missing_skills_logged
    })
}

pub fn log_application(conn: &Connection, input: &Value) -> Result<Value, String> {
    let company = input["company"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("company is required")?;
    let role = input["role"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("role is required")?;

    let job_url = input["job_url"].as_str().map(str::trim).filter(|s| !s.is_empty());
    let external_id = input["external_id"].as_str().map(str::trim).filter(|s| !s.is_empty());
    let platform = input["platform"].as_str().map(str::trim).filter(|s| !s.is_empty());
    let salary_raw = input["salary_raw"].as_str().map(str::trim).filter(|s| !s.is_empty());
    let fx = setting_json(conn, "fx_rates_inr_json", DEFAULT_FX_RATES);
    let parsed_lpa = input["salary_inr_lpa"]
        .as_f64()
        .or_else(|| salary_raw.and_then(|s| parse_salary_inr_lpa(s, &fx).0));
    let salary_undisclosed = input["salary_undisclosed"]
        .as_bool()
        .unwrap_or_else(|| parsed_lpa.is_none());
    let country = input["country"]
        .as_str()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "IN".to_string());
    let location = input["location"].as_str().map(str::trim);
    let experience_req = input["experience_req"].as_str().map(str::trim);
    let status = input["status"]
        .as_str()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "queued".to_string());
    let skip_reason = input["skip_reason"].as_str().map(str::trim);
    let resume_version_id = input["resume_version_id"].as_i64();
    let note_text = input["note_text"].as_str().map(str::trim);
    let match_score = input["match_score"].as_i64().unwrap_or(0);
    let missing_skills_json = if !input["missing_skills"].is_null() {
        Some(val_to_json_str(&input["missing_skills"], "[]"))
    } else {
        input["missing_skills_json"].as_str().map(str::to_string)
    };

    let ts = now_sec();
    let applied_at = if status == "applied" { Some(ts) } else { None };
    let follow_up_at = if status == "applied" {
        Some(ts + SEVEN_DAYS_SEC)
    } else {
        None
    };

    let existing_id: Option<i64> = if let Some(url) = job_url {
        conn.query_row(
            "SELECT id FROM applications WHERE job_url = ?1 LIMIT 1",
            params![url],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
    } else {
        conn.query_row(
            "SELECT id FROM applications WHERE lower(company) = lower(?1) AND lower(role) = lower(?2) LIMIT 1",
            params![company, role],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
    };

    let id = if let Some(eid) = existing_id {
        conn.execute(
            "UPDATE applications SET
                external_id = COALESCE(?1, external_id),
                company = ?2,
                role = ?3,
                platform = COALESCE(?4, platform),
                salary_raw = COALESCE(?5, salary_raw),
                salary_inr_lpa = COALESCE(?6, salary_inr_lpa),
                salary_undisclosed = ?7,
                country = ?8,
                location = COALESCE(?9, location),
                experience_req = COALESCE(?10, experience_req),
                status = ?11,
                skip_reason = COALESCE(?12, skip_reason),
                resume_version_id = COALESCE(?13, resume_version_id),
                note_text = COALESCE(?14, note_text),
                match_score = ?15,
                missing_skills_json = COALESCE(?16, missing_skills_json),
                applied_at = COALESCE(?17, applied_at),
                follow_up_at = COALESCE(?18, follow_up_at),
                updated_at = ?19
             WHERE id = ?20",
            params![
                external_id,
                company,
                role,
                platform,
                salary_raw,
                parsed_lpa,
                if salary_undisclosed { 1 } else { 0 },
                country,
                location,
                experience_req,
                status,
                skip_reason,
                resume_version_id,
                note_text,
                match_score,
                missing_skills_json,
                applied_at,
                follow_up_at,
                ts,
                eid
            ],
        )
        .map_err(|e| e.to_string())?;
        eid
    } else {
        conn.execute(
            "INSERT INTO applications (
                job_url, external_id, company, role, platform, salary_raw, salary_inr_lpa,
                salary_undisclosed, country, location, experience_req, status, skip_reason,
                resume_version_id, note_text, match_score, missing_skills_json,
                applied_at, follow_up_at, updated_at
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)",
            params![
                job_url,
                external_id,
                company,
                role,
                platform,
                salary_raw,
                parsed_lpa,
                if salary_undisclosed { 1 } else { 0 },
                country,
                location,
                experience_req,
                status,
                skip_reason,
                resume_version_id,
                note_text,
                match_score,
                missing_skills_json,
                applied_at,
                follow_up_at,
                ts
            ],
        )
        .map_err(|e| e.to_string())?;
        conn.last_insert_rowid()
    };

    if let Some(site) = platform.or_else(|| input["site"].as_str()) {
        if !site.trim().is_empty() {
            record_rate_action(conn, site);
        }
    }

    sync_applied_markdown(conn);

    Ok(json!({
        "id": id,
        "company": company,
        "role": role,
        "status": status,
        "salary_inr_lpa": parsed_lpa,
        "follow_up_at": follow_up_at,
        "updated_at": ts
    }))
}

pub fn list_applications(conn: &Connection, status_filter: Option<&str>) -> Value {
    let sql_all = "SELECT id, job_url, external_id, company, role, platform, salary_raw, salary_inr_lpa,
                   salary_undisclosed, country, location, experience_req, status, skip_reason,
                   resume_version_id, note_text, match_score, missing_skills_json,
                   applied_at, follow_up_at, updated_at
                   FROM applications ORDER BY updated_at DESC, id DESC";
    let sql_filtered = "SELECT id, job_url, external_id, company, role, platform, salary_raw, salary_inr_lpa,
                        salary_undisclosed, country, location, experience_req, status, skip_reason,
                        resume_version_id, note_text, match_score, missing_skills_json,
                        applied_at, follow_up_at, updated_at
                        FROM applications WHERE lower(status) = lower(?1) ORDER BY updated_at DESC, id DESC";

    let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<Value> {
        let missing_raw: Option<String> = row.get(17)?;
        Ok(json!({
            "id": row.get::<_, i64>(0)?,
            "job_url": row.get::<_, Option<String>>(1)?,
            "external_id": row.get::<_, Option<String>>(2)?,
            "company": row.get::<_, String>(3)?,
            "role": row.get::<_, String>(4)?,
            "platform": row.get::<_, Option<String>>(5)?,
            "salary_raw": row.get::<_, Option<String>>(6)?,
            "salary_inr_lpa": row.get::<_, Option<f64>>(7)?,
            "salary_undisclosed": row.get::<_, i64>(8)? != 0,
            "country": row.get::<_, Option<String>>(9)?,
            "location": row.get::<_, Option<String>>(10)?,
            "experience_req": row.get::<_, Option<String>>(11)?,
            "status": row.get::<_, String>(12)?,
            "skip_reason": row.get::<_, Option<String>>(13)?,
            "resume_version_id": row.get::<_, Option<i64>>(14)?,
            "note_text": row.get::<_, Option<String>>(15)?,
            "match_score": row.get::<_, i64>(16)?,
            "missing_skills": parse_json_or_default(missing_raw, json!([])),
            "applied_at": row.get::<_, Option<f64>>(18)?,
            "follow_up_at": row.get::<_, Option<f64>>(19)?,
            "updated_at": row.get::<_, f64>(20)?
        }))
    };

    let mut out = Vec::new();
    match status_filter.map(str::trim).filter(|s| !s.is_empty()) {
        Some(status) => {
            if let Ok(mut stmt) = conn.prepare(sql_filtered) {
                if let Ok(rows) = stmt.query_map(params![status], map_row) {
                    out.extend(rows.flatten());
                }
            }
        }
        None => {
            if let Ok(mut stmt) = conn.prepare(sql_all) {
                if let Ok(rows) = stmt.query_map([], map_row) {
                    out.extend(rows.flatten());
                }
            }
        }
    }
    Value::Array(out)
}

pub fn update_application_status(
    conn: &Connection,
    id: i64,
    status: &str,
    note: Option<&str>,
) -> Result<Value, String> {
    let status_clean = status.trim().to_lowercase();
    if status_clean.is_empty() {
        return Err("status is required".into());
    }
    let ts = now_sec();
    let applied_at = if status_clean == "applied" {
        Some(ts)
    } else {
        None
    };
    let follow_up_at = if status_clean == "applied" {
        Some(ts + SEVEN_DAYS_SEC)
    } else {
        None
    };
    let changed = conn
        .execute(
            "UPDATE applications SET
                status = ?1,
                note_text = COALESCE(?2, note_text),
                applied_at = COALESCE(?3, applied_at),
                follow_up_at = COALESCE(?4, follow_up_at),
                updated_at = ?5
             WHERE id = ?6",
            params![status_clean, note, applied_at, follow_up_at, ts, id],
        )
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err(format!("Application {id} not found"));
    }
    sync_applied_markdown(conn);
    Ok(json!({
        "id": id,
        "status": status_clean,
        "note_text": note,
        "follow_up_at": follow_up_at,
        "updated_at": ts
    }))
}

pub fn export_csv(conn: &Connection) -> String {
    let mut csv = String::from(
        "id,company,role,platform,country,location,salary_raw,salary_inr_lpa,status,skip_reason,match_score,job_url,note_text\n",
    );
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, company, role, COALESCE(platform,''), COALESCE(country,''), COALESCE(location,''),
                COALESCE(salary_raw,''), salary_inr_lpa, status, COALESCE(skip_reason,''),
                match_score, COALESCE(job_url,''), COALESCE(note_text,'')
         FROM applications ORDER BY id ASC",
    ) else {
        return csv;
    };
    let rows = stmt.query_map([], |row| {
        let lpa: Option<f64> = row.get(7)?;
        Ok(vec![
            row.get::<_, i64>(0)?.to_string(),
            csv_escape(&row.get::<_, String>(1)?),
            csv_escape(&row.get::<_, String>(2)?),
            csv_escape(&row.get::<_, String>(3)?),
            csv_escape(&row.get::<_, String>(4)?),
            csv_escape(&row.get::<_, String>(5)?),
            csv_escape(&row.get::<_, String>(6)?),
            lpa.map(|v| format!("{v:.2}")).unwrap_or_default(),
            csv_escape(&row.get::<_, String>(8)?),
            csv_escape(&row.get::<_, String>(9)?),
            row.get::<_, i64>(10)?.to_string(),
            csv_escape(&row.get::<_, String>(11)?),
            csv_escape(&row.get::<_, String>(12)?),
        ]
        .join(","))
    });
    if let Ok(iter) = rows {
        for line in iter.flatten() {
            csv.push_str(&line);
            csv.push('\n');
        }
    }
    csv
}

pub fn sync_applied_markdown(conn: &Connection) {
    let Some(parent) = ws().parent().map(|p| p.to_path_buf()) else {
        return;
    };
    let path = parent.join("applied_jobs.md");

    let mut applied_rows = Vec::new();
    let mut skipped_rows = Vec::new();

    if let Ok(mut stmt) = conn.prepare(
        "SELECT company, role, COALESCE(platform,''), COALESCE(country,''),
                COALESCE(salary_raw,''), salary_inr_lpa, status,
                COALESCE(skip_reason,''), COALESCE(job_url,''), COALESCE(note_text,'')
         FROM applications ORDER BY updated_at DESC, id DESC",
    ) {
        let iter = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<f64>>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
            ))
        });
        if let Ok(rows) = iter {
            for (company, role, platform, country, salary_raw, salary_lpa, status, skip_reason, url, note) in rows.flatten() {
                let sal = if !salary_raw.is_empty() {
                    salary_raw
                } else if let Some(v) = salary_lpa {
                    format!("{v:.2} LPA")
                } else {
                    "Undisclosed".to_string()
                };
                let line = match status.as_str() {
                    "applied" | "interview" | "offer" => {
                        format!(
                            "| {} | {} | {} | {} | {} | {} | {} | {} |",
                            md_escape(&company),
                            md_escape(&role),
                            md_escape(&platform),
                            md_escape(&country),
                            md_escape(&sal),
                            md_escape(&status),
                            md_escape(&url),
                            md_escape(&note)
                        )
                    }
                    "rejected" | "skipped" | "filtered" => {
                        format!(
                            "| {} | {} | {} | {} | {} | {} | {} |",
                            md_escape(&company),
                            md_escape(&role),
                            md_escape(&country),
                            md_escape(&sal),
                            md_escape(&status),
                            md_escape(&skip_reason),
                            md_escape(&url)
                        )
                    }
                    _ => continue,
                };
                if matches!(status.as_str(), "applied" | "interview" | "offer") {
                    applied_rows.push(line);
                } else {
                    skipped_rows.push(line);
                }
            }
        }
    }

    let mut md = String::from("# Applied Jobs Tracker\n\n## Applied\n\n");
    md.push_str("| Company | Role | Platform | Country | Salary | Status | URL | Note |\n");
    md.push_str("| --- | --- | --- | --- | --- | --- | --- | --- |\n");
    if applied_rows.is_empty() {
        md.push_str("| _None yet_ | | | | | | | |\n");
    } else {
        for r in applied_rows {
            md.push_str(&r);
            md.push('\n');
        }
    }

    md.push_str("\n## Rejected / Skipped\n\n");
    md.push_str("| Company | Role | Country | Salary | Status | Reason | URL |\n");
    md.push_str("| --- | --- | --- | --- | --- | --- | --- |\n");
    if skipped_rows.is_empty() {
        md.push_str("| _None yet_ | | | | | | |\n");
    } else {
        for r in skipped_rows {
            md.push_str(&r);
            md.push('\n');
        }
    }

    let _ = std::fs::write(path, md);
}

pub fn upsert_project(conn: &Connection, p: &Value) -> Result<i64, String> {
    let source = p["source"].as_str().map(str::trim).unwrap_or("github");
    let name = p["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("project name is required")?;
    let repo_url = p["repo_url"].as_str().map(str::trim);
    let live_url = p["live_url"].as_str().map(str::trim);
    let description = p["description"].as_str().map(str::trim);
    let readme_summary = p["readme_summary"].as_str().map(str::trim);
    let tech_stack_json = if !p["tech_stack"].is_null() {
        val_to_json_str(&p["tech_stack"], "[]")
    } else {
        p["tech_stack_json"].as_str().unwrap_or("[]").to_string()
    };
    let highlights_json = if !p["highlights"].is_null() {
        val_to_json_str(&p["highlights"], "[]")
    } else {
        p["highlights_json"].as_str().unwrap_or("[]").to_string()
    };
    let stars = p["stars"].as_i64().unwrap_or(0);
    let ts = now_sec();

    conn.execute(
        "INSERT INTO projects(source, name, repo_url, live_url, description, readme_summary, tech_stack_json, stars, updated_at, highlights_json)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
         ON CONFLICT(name) DO UPDATE SET
            source = excluded.source,
            repo_url = COALESCE(excluded.repo_url, projects.repo_url),
            live_url = COALESCE(excluded.live_url, projects.live_url),
            description = COALESCE(excluded.description, projects.description),
            readme_summary = COALESCE(excluded.readme_summary, projects.readme_summary),
            tech_stack_json = excluded.tech_stack_json,
            stars = excluded.stars,
            updated_at = excluded.updated_at,
            highlights_json = excluded.highlights_json",
        params![
            source,
            name,
            repo_url,
            live_url,
            description,
            readme_summary,
            tech_stack_json,
            stars,
            ts,
            highlights_json
        ],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row("SELECT id FROM projects WHERE name = ?1", params![name], |row| row.get(0))
        .map_err(|e| e.to_string())
}

pub fn list_projects(conn: &Connection) -> Value {
    let mut out = Vec::new();
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, source, name, repo_url, live_url, description, readme_summary,
                tech_stack_json, stars, updated_at, highlights_json
         FROM projects ORDER BY stars DESC, updated_at DESC",
    ) else {
        return Value::Array(out);
    };
    let rows = stmt.query_map([], |row| {
        Ok(json!({
            "id": row.get::<_, i64>(0)?,
            "source": row.get::<_, String>(1)?,
            "name": row.get::<_, String>(2)?,
            "repo_url": row.get::<_, Option<String>>(3)?,
            "live_url": row.get::<_, Option<String>>(4)?,
            "description": row.get::<_, Option<String>>(5)?,
            "readme_summary": row.get::<_, Option<String>>(6)?,
            "tech_stack": parse_json_or_default(row.get(7)?, json!([])),
            "stars": row.get::<_, i64>(8)?,
            "updated_at": row.get::<_, f64>(9)?,
            "highlights": parse_json_or_default(row.get(10)?, json!([]))
        }))
    });
    if let Ok(iter) = rows {
        out.extend(iter.flatten());
    }
    Value::Array(out)
}

pub fn save_resume_version(conn: &Connection, v: &Value) -> Result<i64, String> {
    let name = v["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("resume name is required")?;
    let template = v["template"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("default");
    let target_role = v["target_role"].as_str().map(str::trim);
    let target_company = v["target_company"].as_str().map(str::trim);
    let data_json = if !v["data"].is_null() {
        val_to_json_str(&v["data"], "{}")
    } else if let Some(s) = v["data_json"].as_str() {
        s.to_string()
    } else {
        "{}".to_string()
    };
    let pdf_path = v["pdf_path"].as_str().map(str::trim);
    let ats_score = v["ats_score"].as_i64().unwrap_or(0);
    let ts = now_sec();

    conn.execute(
        "INSERT INTO resume_versions(name, template, target_role, target_company, data_json, pdf_path, ats_score, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![name, template, target_role, target_company, data_json, pdf_path, ats_score, ts],
    )
    .map_err(|e| e.to_string())?;
    Ok(conn.last_insert_rowid())
}

pub fn list_resume_versions(conn: &Connection) -> Value {
    let mut out = Vec::new();
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, name, template, target_role, target_company, data_json, pdf_path, ats_score, created_at
         FROM resume_versions ORDER BY created_at DESC, id DESC",
    ) else {
        return Value::Array(out);
    };
    let rows = stmt.query_map([], |row| {
        Ok(json!({
            "id": row.get::<_, i64>(0)?,
            "name": row.get::<_, String>(1)?,
            "template": row.get::<_, String>(2)?,
            "target_role": row.get::<_, Option<String>>(3)?,
            "target_company": row.get::<_, Option<String>>(4)?,
            "data": parse_json_or_default(row.get(5)?, json!({})),
            "pdf_path": row.get::<_, Option<String>>(6)?,
            "ats_score": row.get::<_, i64>(7)?,
            "created_at": row.get::<_, f64>(8)?
        }))
    });
    if let Ok(iter) = rows {
        out.extend(iter.flatten());
    }
    Value::Array(out)
}

pub fn rate_limit_status(conn: &Connection, site: &str) -> Value {
    let key = site.trim().to_lowercase();
    let cadence_min_sec = setting_f64(conn, "cadence_min_sec", 60.0);
    let cadence_max_sec = setting_f64(conn, "cadence_max_sec", 110.0);
    let ts = now_sec();

    let row: Option<(i64, f64, f64)> = conn
        .query_row(
            "SELECT actions_this_hour, window_start, cooldown_until FROM rate_limits WHERE site = ?1",
            params![&key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .unwrap_or(None);

    let (actions_this_hour, cooldown_until) = match row {
        Some((count, window_start, cd)) => {
            let count_now = if ts - window_start >= ONE_HOUR_SEC {
                0
            } else {
                count
            };
            (count_now, cd)
        }
        None => (0, 0.0),
    };

    let wait_seconds = (cooldown_until - ts).max(0.0);
    let allowed = wait_seconds <= 0.0;

    json!({
        "allowed": allowed,
        "wait_seconds": (wait_seconds * 100.0).round() / 100.0,
        "actions_this_hour": actions_this_hour,
        "cadence_min_sec": cadence_min_sec,
        "cadence_max_sec": cadence_max_sec
    })
}

pub fn record_rate_action(conn: &Connection, site: &str) {
    let key = site.trim().to_lowercase();
    if key.is_empty() {
        return;
    }
    let min_sec = setting_f64(conn, "cadence_min_sec", 60.0);
    let max_sec = setting_f64(conn, "cadence_max_sec", 110.0);
    let ts = now_sec();
    let cooldown_until = ts + jitter_sec(min_sec, max_sec);

    let existing: Option<(i64, f64)> = conn
        .query_row(
            "SELECT actions_this_hour, window_start FROM rate_limits WHERE site = ?1",
            params![&key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .unwrap_or(None);

    let (new_count, new_window) = match existing {
        Some((count, window_start)) if ts - window_start < ONE_HOUR_SEC => (count + 1, window_start),
        _ => (1, ts),
    };

    let _ = conn.execute(
        "INSERT INTO rate_limits(site, last_action_at, actions_this_hour, window_start, cooldown_until)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(site) DO UPDATE SET
            last_action_at = excluded.last_action_at,
            actions_this_hour = excluded.actions_this_hour,
            window_start = excluded.window_start,
            cooldown_until = excluded.cooldown_until",
        params![key, ts, new_count, new_window, cooldown_until],
    );
}

pub fn top_skill_gaps(conn: &Connection, limit: usize) -> Value {
    let mut out = Vec::new();
    let Ok(mut stmt) = conn.prepare(
        "SELECT skill, count, last_seen_at, example_roles_json
         FROM jd_skill_gaps ORDER BY count DESC, last_seen_at DESC LIMIT ?1",
    ) else {
        return Value::Array(out);
    };
    let rows = stmt.query_map(params![limit as i64], |row| {
        Ok(json!({
            "skill": row.get::<_, String>(0)?,
            "count": row.get::<_, i64>(1)?,
            "last_seen_at": row.get::<_, f64>(2)?,
            "example_roles": parse_json_or_default(row.get(3)?, json!([]))
        }))
    });
    if let Ok(iter) = rows {
        out.extend(iter.flatten());
    }
    Value::Array(out)
}

pub fn list_project_ideas(conn: &Connection) -> Value {
    let mut out = Vec::new();
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, title, problem, target_skills_json, tech_stack_json,
                mvp_steps_json, resume_bullet_preview, priority_score, status, created_at
         FROM project_ideas ORDER BY priority_score DESC, created_at DESC",
    ) else {
        return Value::Array(out);
    };
    let rows = stmt.query_map([], |row| {
        Ok(json!({
            "id": row.get::<_, i64>(0)?,
            "title": row.get::<_, String>(1)?,
            "problem": row.get::<_, Option<String>>(2)?,
            "target_skills": parse_json_or_default(row.get(3)?, json!([])),
            "tech_stack": parse_json_or_default(row.get(4)?, json!([])),
            "mvp_steps": parse_json_or_default(row.get(5)?, json!([])),
            "resume_bullet_preview": row.get::<_, Option<String>>(6)?,
            "priority_score": row.get::<_, i64>(7)?,
            "status": row.get::<_, String>(8)?,
            "created_at": row.get::<_, f64>(9)?
        }))
    });
    if let Ok(iter) = rows {
        out.extend(iter.flatten());
    }
    Value::Array(out)
}

pub fn generate_project_ideas(conn: &Connection) -> Value {
    let gaps = top_skill_gaps(conn, 10);
    let Some(arr) = gaps.as_array() else {
        return list_project_ideas(conn);
    };
    if arr.is_empty() {
        return list_project_ideas(conn);
    }

    let ts = now_sec();
    let skills_with_counts: Vec<(String, i64)> = arr
        .iter()
        .filter_map(|v| {
            let s = v["skill"].as_str()?.trim().to_string();
            let c = v["count"].as_i64().unwrap_or(1);
            if s.is_empty() { None } else { Some((s, c)) }
        })
        .collect();

    for chunk in skills_with_counts.chunks(3) {
        let target_skills: Vec<String> = chunk.iter().map(|(s, _)| s.clone()).collect();
        let priority: i64 = chunk.iter().map(|(_, c)| *c).sum();
        let primary = &target_skills[0];
        let joined = target_skills.join(", ");
        let title = format!(
            "{} Portfolio Workbench",
            primary
                .split_whitespace()
                .map(|w| {
                    let mut chars = w.chars();
                    match chars.next() {
                        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        );
        let problem = format!(
            "Demonstrate production-ready skills in {joined} missing across target job descriptions."
        );
        let mvp_steps = vec![
            format!("Design core schema and service interface centered on {primary}."),
            format!("Implement end-to-end workflow integrating {joined} with automated tests."),
            "Add README benchmarks, architecture diagram, and one-command local run script.".to_string(),
        ];
        let bullet = format!(
            "Built {title} using {joined} with automated tests, benchmarks, and reproducible deployment."
        );

        let _ = conn.execute(
            "INSERT INTO project_ideas(title, problem, target_skills_json, tech_stack_json, mvp_steps_json, resume_bullet_preview, priority_score, status, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,'new',?8)
             ON CONFLICT(title) DO UPDATE SET
                problem = excluded.problem,
                target_skills_json = excluded.target_skills_json,
                tech_stack_json = excluded.tech_stack_json,
                priority_score = excluded.priority_score",
            params![
                title,
                problem,
                json!(target_skills).to_string(),
                json!(target_skills).to_string(),
                json!(mvp_steps).to_string(),
                bullet,
                priority,
                ts
            ],
        );
    }

    list_project_ideas(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem_db() -> Connection {
        let conn = Connection::open_in_memory().expect("in-memory sqlite");
        init(&conn).expect("init schema");
        conn
    }

    #[test]
    fn init_seeds_default_settings() {
        let conn = mem_db();
        let s = get_settings(&conn);
        assert_eq!(s["github_url"], "https://github.com/Jeevamoorthy");
        assert_eq!(s["linkedin_url"], "https://linkedin.com/in/jeeva-m-i");
        assert_eq!(s["india_salary_floor_lpa"], "6.0");
        assert_eq!(s["foreign_remote_floor_lpa"], "10.0");
        assert_eq!(s["cadence_min_sec"], "60");
        assert_eq!(s["cadence_max_sec"], "110");
        assert_eq!(s["session_soft_cap"], "10");
        assert!(s["country_salary_floors_json"].as_str().unwrap().contains("\"IN\":6.0"));
        assert!(s["fx_rates_inr_json"].as_str().unwrap().contains("\"USD\":84"));
    }

    #[test]
    fn deduplication_blocks_url_and_company_role() {
        let conn = mem_db();
        let first = json!({
            "job_url": "https://example.com/jobs/123",
            "company": "Acme Corp",
            "role": "Backend Engineer",
            "platform": "linkedin",
            "salary_raw": "8 LPA",
            "country": "IN",
            "status": "queued"
        });
        log_application(&conn, &first).expect("log first");

        let dup_url = check_eligibility(&conn, &json!({
            "job_url": "https://example.com/jobs/123",
            "company": "Other Co",
            "role": "Other Role",
            "salary_raw": "12 LPA",
            "country": "IN"
        }));
        assert_eq!(dup_url["eligible"], false);
        assert_eq!(dup_url["duplicate"], true);

        let dup_co_role = check_eligibility(&conn, &json!({
            "job_url": "https://example.com/jobs/999",
            "company": "acme corp",
            "role": "backend engineer",
            "salary_raw": "12 LPA",
            "country": "IN"
        }));
        assert_eq!(dup_co_role["eligible"], false);
        assert_eq!(dup_co_role["duplicate"], true);
    }

    #[test]
    fn country_aware_salary_floor_enforcement() {
        let conn = mem_db();

        let in_low = check_eligibility(&conn, &json!({
            "company": "LowCo",
            "role": "Junior Dev",
            "country": "IN",
            "salary_raw": "₹4 LPA"
        }));
        assert_eq!(in_low["eligible"], false);

        let foreign_low = check_eligibility(&conn, &json!({
            "company": "RemoteLow",
            "role": "Junior Dev",
            "country": "US",
            "remote": true,
            "salary_raw": "₹7 LPA"
        }));
        assert_eq!(foreign_low["eligible"], false);

        let in_ok = check_eligibility(&conn, &json!({
            "company": "GoodIn",
            "role": "SWE",
            "country": "IN",
            "salary_raw": "₹6.5 LPA"
        }));
        assert_eq!(in_ok["eligible"], true);

        let foreign_ok = check_eligibility(&conn, &json!({
            "company": "GoodRemote",
            "role": "SWE",
            "country": "US",
            "remote": true,
            "salary_raw": "$14k/yr"
        }));
        assert_eq!(foreign_ok["eligible"], true);
        let lpa = foreign_ok["salary_inr_lpa"].as_f64().unwrap();
        assert!((lpa - 11.76).abs() < 0.05, "expected ~11.76 LPA, got {lpa}");
    }

    #[test]
    fn rate_limit_enforces_cooldown() {
        let conn = mem_db();
        let before = rate_limit_status(&conn, "linkedin");
        assert_eq!(before["allowed"], true);
        assert_eq!(before["actions_this_hour"], 0);

        record_rate_action(&conn, "linkedin");
        let after = rate_limit_status(&conn, "linkedin");
        assert_eq!(after["allowed"], false);
        assert!(after["wait_seconds"].as_f64().unwrap() > 50.0);
        assert_eq!(after["actions_this_hour"], 1);
    }

    #[test]
    fn generates_project_ideas_from_skill_gaps() {
        let conn = mem_db();
        let _ = check_eligibility(&conn, &json!({
            "company": "GapCo",
            "role": "Cloud Engineer",
            "country": "IN",
            "salary_raw": "10 LPA",
            "missing_skills": ["kubernetes", "terraform", "redis"]
        }));
        let _ = check_eligibility(&conn, &json!({
            "company": "GapCo2",
            "role": "Platform Engineer",
            "country": "IN",
            "salary_raw": "12 LPA",
            "missing_skills": ["kubernetes"]
        }));

        let gaps = top_skill_gaps(&conn, 5);
        assert_eq!(gaps[0]["skill"], "kubernetes");
        assert_eq!(gaps[0]["count"], 2);

        let ideas = generate_project_ideas(&conn);
        let arr = ideas.as_array().expect("ideas array");
        assert!(!arr.is_empty());
        assert!(arr[0]["resume_bullet_preview"].as_str().unwrap().contains("kubernetes"));
        assert!(!arr[0]["mvp_steps"].as_array().unwrap().is_empty());
    }
}
