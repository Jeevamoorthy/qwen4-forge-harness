#![windows_subsystem = "windows"]

use std::net::TcpStream;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread;
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn port_open(port: u16) -> bool {
    TcpStream::connect_timeout(&format!("127.0.0.1:{port}").parse().unwrap(), Duration::from_millis(150)).is_ok()
}

fn find_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("target").join("release").join("qwen4-pane.exe").exists() {
                return dir.to_path_buf();
            }
            if dir.join("qwen4.exe").exists() {
                return dir.to_path_buf();
            }
            if let Some(parent) = dir.parent().and_then(|p| p.parent()) {
                if parent.join("target").join("release").join("qwen4-pane.exe").exists() {
                    return parent.to_path_buf();
                }
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn find_browser() -> Option<PathBuf> {
    let candidates = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    ];
    candidates.iter().map(PathBuf::from).find(|p| p.exists())
}

fn start_proxy(root: &Path) -> Option<Child> {
    let exe = root.join("target").join("release").join("qwen4-pane.exe");
    if port_open(18085) {
        // Reuse only the current build. Never stop another process to claim a port.
        let script = r#"$ErrorActionPreference='Stop'
$owner = Get-NetTCPConnection -LocalPort 18085 -State Listen | Select-Object -First 1 -ExpandProperty OwningProcess
$p = Get-Process -Id $owner
$expected = [IO.Path]::GetFullPath($env:FORGE_PROXY_EXE)
if ($p.Path -eq $expected -and $p.StartTime.ToUniversalTime() -ge (Get-Item -LiteralPath $expected).LastWriteTimeUtc) { exit 10 }
exit 20
"#;
        let code = Command::new("powershell").args(["-NoProfile", "-Command", script])
            .env("FORGE_PROXY_EXE", &exe).creation_flags(CREATE_NO_WINDOW)
            .status().ok().and_then(|s| s.code()).unwrap_or(20);
        if code == 10 { return None; }
        if code != 0 {
            let _ = Command::new("powershell").args(["-NoProfile", "-Command",
                "Add-Type -AssemblyName PresentationFramework; [System.Windows.MessageBox]::Show('Port 18085 is already in use by another or older process. Close the older Live Browser window and try again.','Qwen4 Forge')"
            ]).creation_flags(CREATE_NO_WINDOW).status();
            std::process::exit(1);
        }
    }
    if !exe.exists() {
        return None;
    }
    let child = Command::new(exe)
        .arg("proxy")
        .current_dir(root)
        .env("QWEN4_ROOT", root)
        .env("PROXY_PORT", "18085")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()?;
    for _ in 0..60 {
        if port_open(18085) {
            break;
        }
        thread::sleep(Duration::from_millis(120));
    }
    Some(child)
}

fn start_engine(root: &Path) {
    // Ask the proxy to coordinate startup and capture supervisor output.
    let script = r#"$ErrorActionPreference = 'Stop'
for ($i = 0; $i -lt 60; $i++) {
    try {
        Invoke-RestMethod -Uri 'http://127.0.0.1:18085/api/engine/start' -Method Post -ContentType 'application/json' -Body '{"ctx":65536,"vision":true}' -TimeoutSec 5 | Out-Null
        exit 0
    } catch { Start-Sleep -Seconds 1 }
}
exit 1
"#;
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-Command", script])
        .current_dir(root)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn cleanup(_root: &Path, mut proxy: Option<Child>) {
    if let Some(ref mut child) = proxy {
        // Ask this proxy to stop only the engine it owns.
        let _ = Command::new("powershell").args(["-NoProfile", "-Command",
            "try { Invoke-RestMethod -Method Post -Uri 'http://127.0.0.1:18085/api/engine/stop' -TimeoutSec 10 | Out-Null } catch {}"
        ]).creation_flags(CREATE_NO_WINDOW).status();
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn main() {
    let root = find_root();
    let proxy = start_proxy(&root);
    start_engine(&root);
    let url = "http://127.0.0.1:18085";

    if let Some(browser) = find_browser() {
        // Unique profile per launch guarantees a dedicated process that stays alive until window close.
        let profile = std::env::temp_dir().join(format!("qwen4_forge_ui_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&profile);
        let started = std::time::Instant::now();
        let mut win = Command::new(browser)
            .arg(format!("--app={url}"))
            .arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--window-size=1440,900",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--disable-component-extensions-with-background-pages",
                "--disable-features=Translate",
            ])
            .spawn();
        if let Ok(ref mut child) = win {
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(&profile);
        // Guard against Edge handing off to an existing instance and exiting immediately.
        if started.elapsed() < Duration::from_secs(3) {
            cleanup(&root, proxy);
            return;
        }
    } else {
        let _ = Command::new("cmd").args(["/C", "start", "", url]).creation_flags(CREATE_NO_WINDOW).spawn();
        return;
    }

    cleanup(&root, proxy);
}




