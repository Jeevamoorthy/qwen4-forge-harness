//! Anti-slop human writing linter and guardrail engine for resumes, notes, and cover letters.
use serde_json::{json, Value};

const BANNED_PHRASES: &[(&str, &str)] = &[
    ("passionate", "Show what you built instead of calling yourself passionate."),
    ("spearheaded", "Use 'built', 'designed', or 'shipped'."),
    ("leverage", "Use 'used' or name the exact tool."),
    ("leveraged", "Use 'used' or name the exact tool."),
    ("delve", "Remove filler word."),
    ("results-driven", "Replace with a concrete outcome."),
    ("dynamic", "Remove vague adjective."),
    ("synergy", "Remove buzzword."),
    ("thrilled", "Be direct instead of overly enthusiastic."),
    ("excited to apply", "Open with a concrete match to the role instead."),
    ("rockstar", "Remove cliché."),
    ("ninja", "Remove cliché."),
    ("guru", "Remove cliché."),
    ("tapestry", "Remove AI-style metaphor."),
    ("seamless", "Describe the actual latency or behavior."),
    ("seamlessly", "Describe the actual latency or behavior."),
    ("cutting-edge", "Name the exact model or SDK."),
    ("game-changing", "Describe what changed in measurable terms."),
    ("thought leader", "Remove cliché."),
    ("team player", "Show a collaboration outcome instead."),
    ("hardworking", "Remove generic self-description."),
    ("self-starter", "Remove generic self-description."),
    ("i am writing to express my interest", "Cut opener; lead with relevant proof."),
    ("dear hiring manager", "Use a direct opening without boilerplate."),
    ("to whom it may concern", "Use a direct opening without boilerplate."),
    ("utilize", "Use 'use'."),
    ("utilized", "Use 'used'."),
];

const FAKE_EXPERIENCE_PATTERNS: &[&str] = &[
    "years of experience",
    "years experience",
    "yrs of experience",
    "yrs experience",
    "seasoned engineer",
    "senior developer",
    "principal engineer",
];

pub fn lint_text(text: &str, kind: &str) -> Value {
    let lower = text.to_ascii_lowercase();
    let mut issues: Vec<Value> = Vec::new();
    let mut score: i32 = 100;

    for (phrase, fix) in BANNED_PHRASES {
        if lower.contains(phrase) {
            score -= 8;
            issues.push(json!({
                "severity": "warn",
                "rule": "banned_cliche",
                "match": phrase,
                "fix": fix
            }));
        }
    }

    for pat in FAKE_EXPERIENCE_PATTERNS {
        if lower.contains(pat) {
            score -= 20;
            issues.push(json!({
                "severity": "error",
                "rule": "unverified_experience",
                "match": pat,
                "fix": "Frame honestly as B.Tech AI & DS student (2023-2027) with 2 internships and shipped projects."
            }));
        }
    }

    let em_dashes = text.chars().filter(|&c| c == '—').count();
    if em_dashes > 0 {
        score -= (em_dashes as i32) * 3;
        issues.push(json!({
            "severity": "warn",
            "rule": "em_dash",
            "match": format!("{em_dashes} em-dash(es)"),
            "fix": "Replace em-dashes with ASCII hyphens (-) or short sentences."
        }));
    }

    let words = text.split_whitespace().count();
    match kind {
        "note" => {
            if words > 140 {
                score -= 10;
                issues.push(json!({
                    "severity": "warn",
                    "rule": "length",
                    "match": format!("{words} words"),
                    "fix": "Keep application notes tight at 70-120 words."
                }));
            } else if words < 25 && !text.trim().is_empty() {
                score -= 10;
                issues.push(json!({
                    "severity": "warn",
                    "rule": "length",
                    "match": format!("{words} words"),
                    "fix": "Include at least one concrete project proof point matching the role."
                }));
            }
        }
        "bullet" => {
            if words > 34 {
                score -= 8;
                issues.push(json!({
                    "severity": "warn",
                    "rule": "length",
                    "match": format!("{words} words"),
                    "fix": "Trim resume bullets to <= 2 lines (15-28 words)."
                }));
            }
        }
        _ => {}
    }

    let clean_score = score.clamp(0, 100);
    let has_errors = issues.iter().any(|i| i["severity"] == "error");
    json!({
        "score": clean_score,
        "words": words,
        "ok": !has_errors && clean_score >= 70,
        "issues": issues
    })
}

pub fn sanitize_ascii(text: &str) -> String {
    text.replace('—', "-").replace('–', "-").replace('’', "'").replace('“', "\"").replace('”', "\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_cliches_and_fake_experience() {
        let bad = "I am passionate and excited to apply with 5 years of experience — let's leverage synergy.";
        let res = lint_text(bad, "note");
        assert_eq!(res["ok"], false);
        assert!(res["score"].as_i64().unwrap() < 70);
        assert!(res["issues"].as_array().unwrap().len() >= 4);
    }

    #[test]
    fn passes_direct_human_note() {
        let good = "Built a real-time 5-stream CCTV analytics pipeline on NVIDIA DeepStream and CUDA at Sankara Eye Hospital, plus Proposera AI (Python, RAG, LLM proposal generator). As a B.Tech AI & DS student with 2 internships, I focus on low-latency backend and vision systems that ship cleanly. Happy to walk through the repo or build a quick prototype for your team.";
        let res = lint_text(good, "note");
        assert_eq!(res["ok"], true);
        assert!(res["score"].as_i64().unwrap() >= 90);
    }
}
