#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;

use browser::manager::BrowserTabManager;
use browser::profile::resolve_workspace_root;
use std::process::Command;

fn run_stop_script(root: &std::path::Path) {
    let script = root.join("stop_qwen4.ps1");
    if script.exists() {
        let mut cmd = Command::new("powershell");
        cmd.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &script.to_string_lossy(),
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        let _ = cmd.spawn();
    }
}

#[tauri::command]
fn stop_engine() -> Result<(), String> {
    run_stop_script(&resolve_workspace_root());
    Ok(())
}

fn ensure_proxy_running(root: &std::path::Path) {
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    let addr: SocketAddr = "127.0.0.1:8080".parse().unwrap();
    if TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok() {
        return;
    }
    let candidates = [
        root.join("target").join("debug").join("qwen4-pane.exe"),
        root.join("target").join("release").join("qwen4-pane.exe"),
    ];
    let Some(exe) = candidates.into_iter().find(|p| p.exists()) else {
        return;
    };
    let mut cmd = Command::new(exe);
    cmd.arg("proxy").current_dir(root);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let _ = cmd.spawn();
}

fn main() {
    let root = resolve_workspace_root();
    ensure_proxy_running(&root);
    let tab_manager = BrowserTabManager::new(&root);
    let bridge_root = root.clone();
    let close_root = root.clone();

    tauri::Builder::default()
        .manage(tab_manager)
        .setup(move |app| {
            browser::rpc::start_host_bridge(app.handle().clone(), bridge_root.clone());
            Ok(())
        })
        .on_window_event(move |window, event| {
            if window.label() == "main" {
                if matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                    run_stop_script(&close_root);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            stop_engine,
            browser::browser_tab_list,
            browser::browser_tab_open,
            browser::browser_tab_focus,
            browser::browser_tab_close,
            browser::browser_tab_set_bounds,
            browser::browser_hide_all,
            browser::browser_tab_navigate,
            browser::browser_tab_nav,
            browser::browser_tab_eval,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Qwen4 Forge Desktop");
}
