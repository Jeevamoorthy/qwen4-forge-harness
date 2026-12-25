use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Exclusive lock guarding the persistent WebView2 profile directory.
pub struct ProfileLock {
    lock_path: PathBuf,
    pub data_dir: PathBuf,
}

impl ProfileLock {
    pub fn acquire(workspace_root: &Path) -> Result<Self, String> {
        let base = workspace_root
            .join("Qwen4_Workspace")
            .join("embedded_browser_profile");
        let data_dir = base.join("webview2");
        fs::create_dir_all(&data_dir).map_err(|e| format!("create profile dir: {e}"))?;

        let lock_path = base.join("forge-webview2.lock");
        let pid = std::process::id();

        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut f) => {
                let _ = write!(f, "{pid}");
                Ok(Self { lock_path, data_dir })
            }
            Err(_) => {
                // Recover automatically if the PID in the lockfile is stale/dead.
                let existing = fs::read_to_string(&lock_path).unwrap_or_default();
                let existing_pid: Option<u32> = existing.trim().parse().ok();
                let stale = match existing_pid {
                    None => true,
                    Some(p) if p == pid => true,
                    Some(p) => !is_pid_alive(p),
                };
                if stale {
                    let _ = fs::remove_file(&lock_path);
                    if let Ok(mut f) = OpenOptions::new().write(true).create_new(true).open(&lock_path) {
                        let _ = write!(f, "{pid}");
                    }
                    return Ok(Self { lock_path, data_dir });
                }
                Err(format!(
                    "WebView2 profile is locked by another Forge instance (pid={existing_pid:?}). Close the other instance first."
                ))
            }
        }
    }
}

fn is_pid_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        if let Ok(out) = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
        {
            let txt = String::from_utf8_lossy(&out.stdout);
            return txt.contains(&pid.to_string());
        }
        true
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        false
    }
}

impl Drop for ProfileLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.lock_path);
    }
}

pub fn resolve_workspace_root() -> PathBuf {
    if let Ok(root) = std::env::var("QWEN4_ROOT") {
        return PathBuf::from(root);
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    // When running from desktop/ or desktop/src-tauri/, walk up to the repo root.
    if cwd.ends_with("src-tauri") {
        cwd.parent()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
            .unwrap_or(cwd)
    } else if cwd.ends_with("desktop") {
        cwd.parent().map(Path::to_path_buf).unwrap_or(cwd)
    } else {
        cwd
    }
}
