pub mod dom_bundle;
pub mod download;
pub mod events;
pub mod manager;
pub mod navigation;
pub mod profile;
pub mod rpc;
pub mod tab;

use manager::BrowserTabManager;
use tab::{BrowserTab, TabBounds};
use tauri::{AppHandle, State};

#[tauri::command]
pub fn browser_tab_list(mgr: State<'_, BrowserTabManager>) -> Vec<BrowserTab> {
    mgr.list_tabs()
}

#[tauri::command]
pub fn browser_tab_open(
    app: AppHandle,
    mgr: State<'_, BrowserTabManager>,
    url: String,
    bounds: Option<TabBounds>,
    reuse_existing: Option<bool>,
) -> Result<BrowserTab, String> {
    mgr.open_tab(&app, &url, bounds, reuse_existing.unwrap_or(false))
}

#[tauri::command]
pub fn browser_tab_focus(
    app: AppHandle,
    mgr: State<'_, BrowserTabManager>,
    tab_id: String,
    bounds: Option<TabBounds>,
) -> Result<BrowserTab, String> {
    mgr.focus_tab(&app, &tab_id, bounds)
}

#[tauri::command]
pub fn browser_tab_close(
    app: AppHandle,
    mgr: State<'_, BrowserTabManager>,
    tab_id: String,
) -> Result<Option<BrowserTab>, String> {
    mgr.close_tab(&app, &tab_id)
}

#[tauri::command]
pub fn browser_tab_set_bounds(
    app: AppHandle,
    mgr: State<'_, BrowserTabManager>,
    tab_id: String,
    bounds: TabBounds,
) -> Result<(), String> {
    mgr.set_bounds(&app, &tab_id, bounds)
}

#[tauri::command]
pub fn browser_hide_all(app: AppHandle, mgr: State<'_, BrowserTabManager>) {
    mgr.hide_all(&app, None);
}

#[tauri::command]
pub fn browser_tab_navigate(
    app: AppHandle,
    mgr: State<'_, BrowserTabManager>,
    tab_id: String,
    url: String,
) -> Result<BrowserTab, String> {
    mgr.navigate(&app, &tab_id, &url)
}

#[tauri::command]
pub fn browser_tab_nav(
    app: AppHandle,
    mgr: State<'_, BrowserTabManager>,
    tab_id: String,
    action: String,
) -> Result<(), String> {
    mgr.nav_action(&app, &tab_id, &action)
}

#[tauri::command]
pub fn browser_tab_eval(
    app: AppHandle,
    mgr: State<'_, BrowserTabManager>,
    tab_id: String,
    script: String,
) -> Result<(), String> {
    mgr.eval_js(&app, &tab_id, &script)
}
