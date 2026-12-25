//! Master resume profile management, PDF import, ATS scoring, JD project matching, and GitHub sync.
use crate::{tools::{pdf_text, ws}, writing_guard::lint_text};
use regex::Regex;
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::PathBuf};

pub const DEFAULT_PDF_PATH: &str =
    "";

const TECH_KEYWORDS: &[&str] = &[
    "python", "rust", "c++", "c#", "c", "java", "javascript", "typescript", "go", "golang",
    "sql", "bash", "shell", "html", "css", "react", "next.js", "nextjs", "vue", "angular",
    "svelte", "tailwind", "node.js", "nodejs", "express", "fastapi", "flask", "django",
    "spring", "axum", "tokio", "actix", "rest", "graphql", "grpc", "websocket", "api",
    "postgresql", "postgres", "mysql", "sqlite", "mongodb", "redis", "elasticsearch",
    "supabase", "firebase", "prisma", "docker", "kubernetes", "k8s", "linux", "git",
    "github", "ci/cd", "github actions", "aws", "gcp", "azure", "cloudflare", "vercel",
    "terraform", "nginx", "pytorch", "tensorflow", "keras", "scikit-learn", "opencv",
    "yolo", "yolov8", "deepstream", "cuda", "tensorrt", "onnx", "triton", "nvidia",
    "rag", "llm", "llms", "langchain", "llamaindex", "transformers", "huggingface",
    "embeddings", "vector db", "chromadb", "faiss", "pinecone", "qdrant", "openai",
    "gemini", "ollama", "vllm", "nlp", "computer vision", "machine learning",
    "deep learning", "generative ai", "genai", "mlops", "pandas", "numpy", "scipy",
    "matplotlib", "jupyter", "spark", "airflow", "kafka", "rabbitmq", "celery",
    "microservices", "distributed systems", "streaming", "rtsp", "ffmpeg", "gstreamer",
    "webrtc", "mavlink", "px4", "ardupilot", "ros", "ros2", "embedded", "edge ai",
    "jetson", "raspberry pi", "mqtt", "iot", "testing", "pytest", "playwright",
    "selenium", "ci", "cd", "observability", "prometheus", "grafana", "sentry",
    "security", "oauth", "jwt", "rbac", "fraud detection", "graph neural network", "gnn",
    "xgboost", "lightgbm", "catboost", "android", "flutter", "kotlin", "swift",
    "data structures", "algorithms", "backend", "frontend", "full stack", "fullstack",
    "ai engineer", "ml engineer", "software engineer", "software developer",
];

const STOP_CAPS: &[&str] = &[
    "the", "and", "for", "with", "from", "that", "this", "will", "your", "have",
    "are", "you", "our", "who", "what", "when", "where", "which", "about", "into",
    "more", "must", "can", "may", "role", "team", "work", "years", "year", "degree",
    "experience", "required", "preferred", "strong", "good", "skills", "knowledge",
    "ability", "building", "using", "design", "develop", "build", "write", "create",
    "manage", "support", "lead", "join", "help", "make", "take", "well", "also",
    "plus", "nice", "bonus", "location", "remote", "hybrid", "onsite", "salary",
    "benefits", "company", "engineering", "product", "business", "computer", "science",
    "bachelor", "master", "responsibilities", "requirements", "qualifications",
    "overview", "summary", "position", "job", "description", "apply", "please",
    "note", "including", "such", "other", "all", "any", "not", "but", "they", "their",
    "we", "is", "in", "on", "at", "to", "of", "as", "by", "or", "an", "be",
];

pub fn master_profile_path() -> PathBuf {
    ws().join("resume").join("master_profile.json")
}

pub fn default_profile() -> Value {
    json!({
        "name": "Your Name",
        "headline": "Software Developer",
        "summary": "Configure your master profile in Qwen4_Workspace/resume/master_profile.json or via the Resume Studio pane.",
        "contact": {
            "phone": "+1 000-000-0000",
            "email": "you@example.com",
            "location": "Your City, Country",
            "linkedin": "https://linkedin.com/in/your-profile",
            "github": "https://github.com/your-username"
        },
        "education": [
            {
                "institution": "Your University",
                "degree": "Your Degree",
                "period": "YYYY-YYYY",
                "location": "Your City, Country"
            }
        ],
        "experience": [
            {
                "company": "Example Company",
                "role": "Software Developer",
                "period": "",
                "location": "Remote",
                "bullets": [
                    "Built software modules and API integrations for production workflows.",
                    "Debugged backend issues and collaborated with engineering to ship reliable updates."
                ]
            }
        ],
        "projects": [
            {
                "name": "Example Project",
                "description": "Replace with your project description in Resume Studio.",
                "tech_stack": ["Rust", "TypeScript", "Python"],
                "url": "https://github.com/your-username",
                "highlights": [
                    "Describe key technical architecture or impact."
                ]
            }
        ],
        "skills": {
            "languages": ["Python", "Rust", "C++", "JavaScript", "TypeScript", "SQL"],
            "ai_ml": ["PyTorch", "OpenCV", "YOLO", "Computer Vision", "RAG", "LLM", "NLP", "Machine Learning", "Deep Learning", "Scikit-learn"],
            "systems_video": ["NVIDIA DeepStream", "CUDA", "RTSP", "GStreamer", "FFmpeg", "Edge AI", "Linux"],
            "backend_web": ["FastAPI", "Flask", "REST API", "Node.js", "React", "SQLite", "PostgreSQL", "Git", "Docker"]
        },
        "certifications": [
            "Add your certifications or achievements here"
        ]
    })
}

pub fn load_or_init_master() -> Value {
    let path = master_profile_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(val) = serde_json::from_str::<Value>(&text) {
            return val;
        }
    }
    let profile = default_profile();
    let _ = save_master(&profile);
    profile
}

pub fn save_master(profile: &Value) -> Result<Value, String> {
    let path = master_profile_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let content = serde_json::to_string_pretty(profile).map_err(|e| e.to_string())?;
    std::fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(profile.clone())
}

pub fn import_pdf_profile(path_or_bytes: Option<&[u8]>, path: Option<&str>) -> Result<Value, String> {
    let raw_bytes;
    let bytes = if let Some(b) = path_or_bytes {
        b
    } else {
        let target = path.filter(|s| !s.trim().is_empty()).unwrap_or(DEFAULT_PDF_PATH);
        raw_bytes = std::fs::read(target)
            .map_err(|e| format!("Failed to read PDF at {target}: {e}"))?;
        &raw_bytes
    };

    let raw_text = pdf_text(bytes)?;
    let email_re = Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap();
    let phone_re = Regex::new(r"(?:\+\d{1,3}[\s-]?)?(?:\(?\d{3,5}\)?[\s-]?){2,3}\d{3,4}").unwrap();
    let github_re = Regex::new(r"(?i)(?:https?://)?(?:www\.)?github\.com/[A-Za-z0-9_-]+").unwrap();
    let linkedin_re = Regex::new(r"(?i)(?:https?://)?(?:www\.)?linkedin\.com/in/[A-Za-z0-9_-]+").unwrap();

    let email = email_re.find(&raw_text).map(|m| m.as_str().to_string());
    let phone = phone_re
        .find_iter(&raw_text)
        .map(|m| m.as_str().trim().to_string())
        .find(|s| s.chars().filter(|c| c.is_ascii_digit()).count() >= 10);
    let github = github_re.find(&raw_text).map(|m| normalize_url(m.as_str()));
    let linkedin = linkedin_re.find(&raw_text).map(|m| normalize_url(m.as_str()));
    let char_count = raw_text.chars().count();

    Ok(json!({
        "raw_text": raw_text,
        "extracted_contacts": {
            "email": email,
            "phone": phone,
            "github": github,
            "linkedin": linkedin
        },
        "char_count": char_count
    }))
}

fn normalize_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(['/', '.', ',', ')']);
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

fn contains_term(haystack_lower: &str, term: &str) -> bool {
    let needle = term.to_ascii_lowercase();
    if needle.is_empty() {
        return false;
    }
    if needle.len() <= 2 && needle.chars().all(|c| c.is_ascii_alphabetic()) {
        // Word-boundary check for short terms like "c", "go", "ci", "cd", "ai"
        return Regex::new(&format!(r"(?i)(?:^|[^a-z0-9_]){}(?:$|[^a-z0-9_])", regex::escape(&needle)))
            .map(|re| re.is_match(haystack_lower))
            .unwrap_or(false);
    }
    haystack_lower.contains(&needle)
}

fn extract_keywords(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut found = BTreeSet::new();

    for &kw in TECH_KEYWORDS {
        if contains_term(&lower, kw) {
            found.insert(kw.to_string());
        }
    }

    // Also pick up capitalized technical/code tokens (e.g., Next.js, FastAPI, LangGraph, CUDA).
    let token_re = Regex::new(r"\b[A-Z][A-Za-z0-9+#._/-]{1,24}\b").unwrap();
    for mat in token_re.find_iter(text) {
        let raw = mat.as_str().trim_end_matches(['.', ',', '/', '-', '_']);
        let key = raw.to_ascii_lowercase();
        if raw.len() < 2 || STOP_CAPS.contains(&key.as_str()) {
            continue;
        }
        let looks_tech = raw.chars().skip(1).any(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            || raw.contains('.')
            || raw.contains('#')
            || raw.contains('+');
        if looks_tech {
            found.insert(key);
        }
    }

    found.into_iter().collect()
}

fn collect_strings(val: &Value, out: &mut String) {
    match val {
        Value::String(s) => {
            out.push_str(s);
            out.push(' ');
        }
        Value::Array(arr) => {
            for item in arr {
                collect_strings(item, out);
            }
        }
        Value::Object(map) => {
            for (_, v) in map {
                collect_strings(v, out);
            }
        }
        _ => {}
    }
}

pub fn ats_score(profile: &Value, jd_text: &str) -> Value {
    let jd_keywords = extract_keywords(jd_text);
    let mut profile_blob = String::new();
    collect_strings(profile, &mut profile_blob);
    let profile_lower = profile_blob.to_ascii_lowercase();

    let mut matched = Vec::new();
    let mut missing = Vec::new();
    for kw in &jd_keywords {
        if contains_term(&profile_lower, kw) {
            matched.push(kw.clone());
        } else {
            missing.push(kw.clone());
        }
    }

    let keyword_match_pct = if jd_keywords.is_empty() {
        0.0
    } else {
        ((matched.len() as f64) * 100.0 / (jd_keywords.len() as f64) * 10.0).round() / 10.0
    };

    let contact = &profile["contact"];
    let has_contact = non_empty_str(&profile["name"])
        && non_empty_str(&contact["email"])
        && non_empty_str(&contact["phone"]);
    let has_links = non_empty_str(&contact["github"]) || non_empty_str(&contact["linkedin"]);
    let has_education = non_empty_arr(&profile["education"]);
    let has_experience = non_empty_arr(&profile["experience"]);
    let has_projects = non_empty_arr(&profile["projects"]);
    let has_skills = match &profile["skills"] {
        Value::Object(m) => m.values().any(non_empty_arr),
        Value::Array(a) => !a.is_empty(),
        _ => false,
    };

    let checks = json!({
        "contact": has_contact,
        "links": has_links,
        "education": has_education,
        "experience": has_experience,
        "projects": has_projects,
        "skills": has_skills
    });
    let structural_passed = [has_contact, has_links, has_education, has_experience, has_projects, has_skills]
        .into_iter()
        .filter(|&b| b)
        .count();
    let structural_pct = (structural_passed as f64) * 100.0 / 6.0;

    let mut lint_results = Vec::new();
    let mut lint_scores = Vec::new();
    if let Some(summary) = profile["summary"].as_str().filter(|s| !s.trim().is_empty()) {
        let r = lint_text(summary, "summary");
        lint_scores.push(r["score"].as_f64().unwrap_or(100.0));
        if !r["issues"].as_array().is_none_or(|a| a.is_empty()) {
            lint_results.push(json!({"field": "summary", "lint": r}));
        }
    }
    for (section, key) in [("experience", "bullets"), ("projects", "highlights")] {
        if let Some(items) = profile[section].as_array() {
            for (idx, item) in items.iter().enumerate() {
                if let Some(bullets) = item[key].as_array() {
                    for (bidx, bullet) in bullets.iter().enumerate() {
                        if let Some(text) = bullet.as_str().filter(|s| !s.trim().is_empty()) {
                            let r = lint_text(text, "bullet");
                            lint_scores.push(r["score"].as_f64().unwrap_or(100.0));
                            if !r["issues"].as_array().is_none_or(|a| a.is_empty()) {
                                lint_results.push(json!({
                                    "field": format!("{section}[{idx}].{key}[{bidx}]"),
                                    "lint": r
                                }));
                            }
                        }
                    }
                }
            }
        }
    }

    let writing_avg = if lint_scores.is_empty() {
        100.0
    } else {
        lint_scores.iter().sum::<f64>() / (lint_scores.len() as f64)
    };

    let overall = (keyword_match_pct * 0.60 + structural_pct * 0.25 + writing_avg * 0.15)
        .round()
        .clamp(0.0, 100.0) as i64;

    json!({
        "score": overall,
        "keyword_match_pct": keyword_match_pct,
        "matched_keywords": matched,
        "missing_keywords": missing,
        "writing_lint": {
            "score": writing_avg.round() as i64,
            "ok": lint_results.iter().all(|item| item["lint"]["ok"] == true),
            "flagged": lint_results
        },
        "checks": checks
    })
}

fn non_empty_str(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}

fn non_empty_arr(v: &Value) -> bool {
    v.as_array().is_some_and(|a| !a.is_empty())
}

pub fn match_projects_for_jd(projects: &[Value], jd_text: &str, max_pick: usize) -> Vec<Value> {
    let limit = if max_pick == 0 { 4 } else { max_pick };
    let jd_keywords = extract_keywords(jd_text);
    let jd_tokens: BTreeSet<String> = jd_text
        .split(|c: char| !c.is_alphanumeric() && c != '+' && c != '#' && c != '.')
        .map(|s| s.trim_matches('.').to_ascii_lowercase())
        .filter(|s| s.len() >= 3 && !STOP_CAPS.contains(&s.as_str()))
        .collect();

    let mut scored: Vec<(f64, i64, Value)> = projects
        .iter()
        .map(|proj| {
            let mut stack_text = String::new();
            collect_strings(&proj["tech_stack"], &mut stack_text);
            collect_strings(&proj["topics"], &mut stack_text);
            collect_strings(&proj["language"], &mut stack_text);
            let stack_lower = stack_text.to_ascii_lowercase();

            let mut desc_text = String::new();
            for field in ["name", "title", "description", "summary", "readme_summary", "readme_excerpt", "highlights"] {
                collect_strings(&proj[field], &mut desc_text);
            }
            let desc_lower = desc_text.to_ascii_lowercase();

            let mut score = 0.0;
            let mut matched_terms = BTreeSet::new();

            for kw in &jd_keywords {
                if contains_term(&stack_lower, kw) {
                    score += 3.0;
                    matched_terms.insert(kw.clone());
                } else if contains_term(&desc_lower, kw) {
                    score += 1.5;
                    matched_terms.insert(kw.clone());
                }
            }

            // Secondary overlap on remaining JD words not in TECH_KEYWORDS.
            for tok in &jd_tokens {
                if matched_terms.contains(tok) {
                    continue;
                }
                if contains_term(&desc_lower, tok) {
                    score += 0.35;
                }
            }

            let stars = proj["stars"].as_i64().unwrap_or(0);
            let stars_bonus = (stars as f64).min(50.0) * 0.02;
            let final_score = ((score + stars_bonus) * 100.0).round() / 100.0;

            let mut enriched = proj.clone();
            if let Some(obj) = enriched.as_object_mut() {
                obj.insert("match_score".into(), json!(final_score));
                obj.insert("matched_terms".into(), json!(matched_terms.into_iter().collect::<Vec<_>>()));
            }
            (final_score, stars, enriched)
        })
        .collect();

    scored.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.1.cmp(&a.1))
    });

    scored.into_iter().take(limit).map(|(_, _, v)| v).collect()
}

pub fn parse_github_username(github_url_or_user: &str) -> Result<String, String> {
    let raw = github_url_or_user.trim().trim_start_matches('@');
    if raw.is_empty() {
        return Err("GitHub URL or username is empty.".into());
    }
    let user = if let Some(rest) = raw
        .strip_prefix("https://github.com/")
        .or_else(|| raw.strip_prefix("http://github.com/"))
        .or_else(|| raw.strip_prefix("https://www.github.com/"))
        .or_else(|| raw.strip_prefix("http://www.github.com/"))
        .or_else(|| raw.strip_prefix("github.com/"))
        .or_else(|| raw.strip_prefix("www.github.com/"))
    {
        rest.split('/').next().unwrap_or("")
    } else {
        raw.split('/').next().unwrap_or("")
    };
    let clean = user.trim().trim_end_matches('/');
    let valid = !clean.is_empty()
        && clean.len() <= 39
        && !clean.starts_with('-')
        && !clean.ends_with('-')
        && clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !valid {
        return Err(format!("Invalid GitHub username: {github_url_or_user}"));
    }
    Ok(clean.to_string())
}

fn summarize_readme(markdown: &str) -> String {
    let mut cleaned_lines = Vec::new();
    let mut in_code = false;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code
            || trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with("![")
            || trimmed.starts_with("[![")
            || trimmed.starts_with("<img")
            || trimmed.starts_with("<div")
            || trimmed.starts_with("</div")
            || trimmed.starts_with("<p")
            || trimmed.starts_with("</p")
            || trimmed.starts_with('|')
            || trimmed.starts_with("---")
        {
            continue;
        }
        cleaned_lines.push(trimmed.trim_start_matches(['-', '*', '>', ' ']));
    }
    let joined = cleaned_lines.join(" ");
    let link_re = Regex::new(r"\[([^\]]+)\]\([^)]+\)").unwrap();
    let tag_re = Regex::new(r"<[^>]+>").unwrap();
    let no_links = link_re.replace_all(&joined, "$1");
    let no_tags = tag_re.replace_all(&no_links, "");
    let plain = no_tags.replace(['`', '*', '_'], "");
    let collapsed = plain.split_whitespace().collect::<Vec<_>>().join(" ");

    let sentence_re = Regex::new(r"[^.!?]+[.!?]").unwrap();
    let sentences: Vec<&str> = sentence_re
        .find_iter(&collapsed)
        .map(|m| m.as_str().trim())
        .filter(|s| s.len() > 20)
        .take(3)
        .collect();
    if !sentences.is_empty() {
        sentences.join(" ")
    } else {
        collapsed.chars().take(280).collect()
    }
}

pub async fn fetch_github_projects(
    http: &reqwest::Client,
    github_url_or_user: &str,
    token: Option<&str>,
) -> Result<Vec<Value>, String> {
    let user = parse_github_username(github_url_or_user)?;
    let url = format!("https://api.github.com/users/{user}/repos?sort=updated&per_page=30");
    let mut req = http
        .get(&url)
        .header("User-Agent", "qwen4-forge")
        .header("Accept", "application/vnd.github+json");
    if let Some(tok) = token.filter(|s| !s.trim().is_empty()) {
        req = req.bearer_auth(tok.trim());
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("GitHub API request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub API returned status {}", resp.status()));
    }
    let repos: Vec<Value> = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse GitHub repos JSON: {e}"))?;

    let mut non_forks: Vec<&Value> = repos
        .iter()
        .filter(|r| r["fork"] != true && non_empty_str(&r["name"]))
        .collect();
    non_forks.sort_by(|a, b| {
        b["stargazers_count"]
            .as_i64()
            .unwrap_or(0)
            .cmp(&a["stargazers_count"].as_i64().unwrap_or(0))
            .then_with(|| {
                b["updated_at"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(a["updated_at"].as_str().unwrap_or(""))
            })
    });
    non_forks.truncate(12);

    let mut results = Vec::new();
    for repo in non_forks {
        let name = repo["name"].as_str().unwrap_or("").to_string();
        let full_name = repo["full_name"].as_str().unwrap_or("").to_string();
        let repo_url = repo["html_url"].as_str().unwrap_or("").to_string();
        let description = repo["description"].as_str().unwrap_or("").to_string();
        let language = repo["language"].as_str().unwrap_or("").to_string();
        let stars = repo["stargazers_count"].as_i64().unwrap_or(0);
        let updated_at = repo["updated_at"].as_str().unwrap_or("").to_string();
        let topics: Vec<String> = repo["topics"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t.as_str().map(str::to_string))
            .collect();

        let readme_url = format!("https://api.github.com/repos/{user}/{name}/readme");
        let mut rreq = http
            .get(&readme_url)
            .header("User-Agent", "qwen4-forge")
            .header("Accept", "application/vnd.github.raw+json");
        if let Some(tok) = token.filter(|s| !s.trim().is_empty()) {
            rreq = rreq.bearer_auth(tok.trim());
        }
        let readme_raw = match rreq.send().await {
            Ok(r) if r.status().is_success() => r.text().await.unwrap_or_default(),
            _ => String::new(),
        };

        let readme_summary = summarize_readme(&readme_raw);
        let combined = format!(
            "{} {} {} {} {}",
            name,
            description,
            language,
            topics.join(" "),
            readme_summary
        );
        let mut tech_stack = BTreeSet::new();
        if !language.is_empty() {
            tech_stack.insert(language.to_ascii_lowercase());
        }
        for t in &topics {
            tech_stack.insert(t.to_ascii_lowercase());
        }
        for kw in extract_keywords(&combined) {
            tech_stack.insert(kw);
        }

        let summary = if !readme_summary.is_empty() {
            readme_summary.clone()
        } else {
            description.clone()
        };

        results.push(json!({
            "name": name,
            "full_name": full_name,
            "url": repo_url,
            "repo_url": repo_url,
            "description": description,
            "summary": summary,
            "readme_summary": readme_summary,
            "language": language,
            "topics": topics,
            "tech_stack": tech_stack.into_iter().collect::<Vec<_>>(),
            "stars": stars,
            "updated_at": updated_at,
            "source": "github"
        }));
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_github_usernames_from_urls_and_handles() {
        assert_eq!(parse_github_username("https://github.com/Jeevamoorthy").unwrap(), "Jeevamoorthy");
        assert_eq!(parse_github_username("https://github.com/Jeevamoorthy/").unwrap(), "Jeevamoorthy");
        assert_eq!(parse_github_username("github.com/Jeevamoorthy/MuleNet").unwrap(), "Jeevamoorthy");
        assert_eq!(parse_github_username("@Jeevamoorthy").unwrap(), "Jeevamoorthy");
        assert_eq!(parse_github_username("Jeevamoorthy").unwrap(), "Jeevamoorthy");
        assert!(parse_github_username("").is_err());
        assert!(parse_github_username("https://github.com/-bad").is_err());
    }

    #[test]
    fn scores_ats_keywords_structure_and_lint() {
        let profile = default_profile();
        let jd = "Looking for a Software Developer skilled in Python, FastAPI, OpenCV, CUDA, RAG, Kubernetes, and AWS.";
        let res = ats_score(&profile, jd);
        let pct = res["keyword_match_pct"].as_f64().unwrap();
        assert!(pct > 50.0 && pct < 100.0, "expected partial match, got {pct}");
        assert!(res["matched_keywords"].as_array().unwrap().contains(&json!("python")));
        assert!(res["missing_keywords"].as_array().unwrap().contains(&json!("kubernetes")));
        assert_eq!(res["checks"]["contact"], true);
        assert_eq!(res["checks"]["education"], true);
        assert_eq!(res["checks"]["experience"], true);
        assert_eq!(res["checks"]["projects"], true);
        assert_eq!(res["checks"]["skills"], true);
        assert_eq!(res["writing_lint"]["ok"], true);
    }

    #[test]
    fn ranks_projects_deterministically_for_jd() {
        let projects = vec![
            json!({
                "name": "Proposera AI",
                "description": "RAG proposal generator with LLM workflows",
                "tech_stack": ["Python", "RAG", "LLM", "FastAPI"],
                "stars": 1
            }),
            json!({
                "name": "Multi-Stream CCTV Monitoring System",
                "description": "Real-time RTSP computer vision pipeline",
                "tech_stack": ["Python", "OpenCV", "DeepStream", "CUDA", "RTSP"],
                "stars": 2
            }),
            json!({
                "name": "Static Portfolio",
                "description": "Personal HTML and CSS website",
                "tech_stack": ["HTML", "CSS"],
                "stars": 10
            }),
        ];
        let jd = "Computer Vision Engineer with Python, OpenCV, CUDA, and RTSP streaming experience.";
        let matched = match_projects_for_jd(&projects, jd, 2);
        assert_eq!(matched.len(), 2);
        assert_eq!(matched[0]["name"], "Multi-Stream CCTV Monitoring System");
        assert!(matched[0]["match_score"].as_f64().unwrap() > matched[1]["match_score"].as_f64().unwrap());
        assert!(matched[0]["matched_terms"].as_array().unwrap().contains(&json!("cuda")));
    }
}
