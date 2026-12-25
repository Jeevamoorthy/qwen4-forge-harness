use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadEvent {
    pub tab_id: String,
    pub url: String,
    pub path: Option<String>,
    pub completed: bool,
    pub success: bool,
}

pub fn emit_download(app: &AppHandle, event: DownloadEvent) {
    let _ = app.emit("forge-browser-download", event);
}
