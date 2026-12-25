//! Git-independent pre-edit file snapshots and lightweight unified diffs.

use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Capture the original bytes of `abs_path` once per `(session_id, turn_id, rel_path)`.
/// Returns `Ok(true)` if newly captured, `Ok(false)` if already snapshotted for this turn.
pub fn capture_once(
    db: &Connection,
    session_id: &str,
    turn_id: &str,
    rel_path: &str,
    abs_path: &Path,
) -> Result<bool, String> {
    let exists: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM file_snapshots WHERE session_id=?1 AND turn_id=?2 AND path=?3",
            params![session_id, turn_id, rel_path],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if exists > 0 {
        return Ok(false);
    }

    let (existed, original_bytes) = if abs_path.exists() {
        (1i64, std::fs::read(abs_path).map_err(|e| e.to_string())?)
    } else {
        (0i64, Vec::new())
    };
    let hash = sha256_hex(&original_bytes);
    db.execute(
        "INSERT INTO file_snapshots (session_id, turn_id, path, existed, original_bytes, sha256, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![session_id, turn_id, rel_path, existed, original_bytes, hash, now()],
    )
    .map_err(|e| e.to_string())?;
    Ok(true)
}

/// Revert one file back to its pre-turn snapshot inside `workspace_root`.
pub fn revert_file(
    db: &Connection,
    workspace_root: &Path,
    session_id: &str,
    turn_id: &str,
    rel_path: &str,
) -> Result<(), String> {
    let row: (i64, Vec<u8>) = db
        .query_row(
            "SELECT existed, original_bytes FROM file_snapshots
             WHERE session_id=?1 AND turn_id=?2 AND path=?3",
            params![session_id, turn_id, rel_path],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| format!("snapshot not found for {rel_path}: {e}"))?;

    let target = workspace_root.join(rel_path);
    if row.0 == 0 {
        if target.exists() {
            std::fs::remove_file(&target).map_err(|e| e.to_string())?;
        }
    } else {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&target, &row.1).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Revert every file touched during `turn_id`. Returns list of reverted paths.
pub fn undo_turn(
    db: &Connection,
    workspace_root: &Path,
    session_id: &str,
    turn_id: &str,
) -> Result<Vec<String>, String> {
    let mut stmt = db
        .prepare(
            "SELECT path FROM file_snapshots WHERE session_id=?1 AND turn_id=?2 ORDER BY id DESC",
        )
        .map_err(|e| e.to_string())?;
    let paths: Vec<String> = stmt
        .query_map(params![session_id, turn_id], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();
    for p in &paths {
        revert_file(db, workspace_root, session_id, turn_id, p)?;
    }
    Ok(paths)
}

/// Compact line-based unified diff with `(diff_text, added, removed)`.
// shortcut: O(n*m) LCS capped at 400 lines per side; upgrade to Myers/similar crate for huge files.
pub fn diff_unified(before: &str, after: &str, path: &str) -> (String, usize, usize) {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    if a.len() > 400 || b.len() > 400 {
        let mut out = format!("--- a/{path}\n+++ b/{path}\n@@ -1,{} +1,{} @@\n", a.len(), b.len());
        let added = b.len().saturating_sub(a.len());
        let removed = a.len().saturating_sub(b.len());
        out.push_str(&format!("(large file diff truncated: {} -> {} lines)\n", a.len(), b.len()));
        return (out, added, removed);
    }
    let (n, m) = (a.len(), b.len());
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut out = format!("--- a/{path}\n+++ b/{path}\n@@ -1,{n} +1,{m} @@\n");
    let (mut i, mut j, mut added, mut removed) = (0usize, 0usize, 0usize, 0usize);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(' ');
            out.push_str(a[i]);
            out.push('\n');
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push('-');
            out.push_str(a[i]);
            out.push('\n');
            removed += 1;
            i += 1;
        } else {
            out.push('+');
            out.push_str(b[j]);
            out.push('\n');
            added += 1;
            j += 1;
        }
    }
    while i < n {
        out.push('-');
        out.push_str(a[i]);
        out.push('\n');
        removed += 1;
        i += 1;
    }
    while j < m {
        out.push('+');
        out.push_str(b[j]);
        out.push('\n');
        added += 1;
        j += 1;
    }
    (out, added, removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem_db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE file_snapshots (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT,
             turn_id TEXT, path TEXT, existed INTEGER, original_bytes BLOB, sha256 TEXT, created_at REAL);",
        )
        .unwrap();
        db
    }

    #[test]
    fn captures_once_and_reverts_modified_and_new_files() {
        let db = mem_db();
        let dir = std::env::temp_dir().join(format!("qwen4_snap_{}", now() as u64));
        std::fs::create_dir_all(&dir).unwrap();
        let existing = dir.join("a.txt");
        let created = dir.join("new.txt");
        std::fs::write(&existing, b"v1").unwrap();

        assert!(capture_once(&db, "s1", "t1", "a.txt", &existing).unwrap());
        std::fs::write(&existing, b"v2").unwrap();
        // Second capture in same turn must NOT overwrite v1.
        assert!(!capture_once(&db, "s1", "t1", "a.txt", &existing).unwrap());
        std::fs::write(&existing, b"v3").unwrap();

        assert!(capture_once(&db, "s1", "t1", "new.txt", &created).unwrap());
        std::fs::write(&created, b"created").unwrap();

        let reverted = undo_turn(&db, &dir, "s1", "t1").unwrap();
        assert_eq!(reverted.len(), 2);
        assert_eq!(std::fs::read(&existing).unwrap(), b"v1");
        assert!(!created.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unified_diff_counts_lines() {
        let (diff, add, rem) = diff_unified("a\nb\nc\n", "a\nB\nc\nd\n", "f.txt");
        assert_eq!(add, 2);
        assert_eq!(rem, 1);
        assert!(diff.contains("-b\n"));
        assert!(diff.contains("+B\n"));
        assert!(diff.contains("+d\n"));
    }
}
