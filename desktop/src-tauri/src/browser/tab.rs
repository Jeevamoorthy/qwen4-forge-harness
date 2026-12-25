use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TAB_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn next_tab_id() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let seq = TAB_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("tab_{:08x}{:04x}", (ts & 0xFFFF_FFFF), (seq & 0xFFFF))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TabBounds {
    /// Logical CSS pixels relative to window content area.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default = "default_scale")]
    pub scale_factor: f64,
}

fn default_scale() -> f64 {
    1.0
}

impl TabBounds {
    pub fn clamped(&self) -> (f64, f64, f64, f64) {
        (
            self.x.max(0.0),
            self.y.max(0.0),
            self.width.max(0.0),
            self.height.max(0.0),
        )
    }

    pub fn is_visible(&self) -> bool {
        self.width >= 1.0 && self.height >= 1.0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BrowserTab {
    pub id: String,
    pub webview_label: String,
    pub url: String,
    pub title: String,
    pub active: bool,
    pub loading: bool,
    pub generation: u64,
    pub instantiated: bool,
}

impl BrowserTab {
    pub fn new(id: String, url: String) -> Self {
        let short = id.strip_prefix("tab_").unwrap_or(&id);
        Self {
            webview_label: format!("forge_wv_{short}"),
            id,
            url,
            title: String::new(),
            active: false,
            loading: true,
            generation: 0,
            instantiated: false,
        }
    }
}
