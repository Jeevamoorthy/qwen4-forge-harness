use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NavEvent {
    pub tab_id: String,
    pub url: String,
    pub loading: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewTabRequest {
    pub source_tab_id: String,
    pub url: String,
}

pub fn emit_nav(app: &AppHandle, ev: NavEvent) {
    let _ = app.emit("forge-browser-nav", ev);
}

pub fn emit_new_tab_request(app: &AppHandle, req: NewTabRequest) {
    let _ = app.emit("forge-browser-new-tab", req);
}
