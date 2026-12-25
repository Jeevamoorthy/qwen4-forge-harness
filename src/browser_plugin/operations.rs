//! Operation catalog and metadata powering both validation and `tools.search({ namespace: "browser" })`.

use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RiskTier {
    /// Read-only observation — auto-allowed.
    Auto,
    /// Navigation / interaction — governed by Forge PermissionMode.
    PermissionMode,
    /// High-risk arbitrary JS evaluation in authenticated page context.
    Restricted,
    /// File uploads or non-HTTP navigation — requires explicit approval.
    ExplicitApproval,
}

impl RiskTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::PermissionMode => "permission_mode",
            Self::Restricted => "restricted",
            Self::ExplicitApproval => "explicit_approval",
        }
    }
}

#[derive(Clone, Debug)]
pub struct OperationSpec {
    pub name: &'static str,
    pub namespace: &'static str,
    pub mutating: bool,
    pub risk: RiskTier,
    pub description: &'static str,
}

impl OperationSpec {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "namespace": self.namespace,
            "mutating": self.mutating,
            "risk": self.risk.as_str(),
            "description": self.description,
        })
    }
}

pub const CATALOG: &[OperationSpec] = &[
    OperationSpec { name: "tabs.list", namespace: "browser", mutating: false, risk: RiskTier::Auto, description: "List authoritative browser tabs for the current session." },
    OperationSpec { name: "tabs.open", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Open a new http/https tab and wait for authoritative state ack." },
    OperationSpec { name: "tabs.focus", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Focus a tab by explicit tabID." },
    OperationSpec { name: "tabs.close", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Close a tab by explicit tabID and destroy its WebView." },
    OperationSpec { name: "navigation.navigate", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Navigate explicit tabID to an http/https URL." },
    OperationSpec { name: "navigation.back", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Go back in explicit tabID history." },
    OperationSpec { name: "navigation.forward", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Go forward in explicit tabID history." },
    OperationSpec { name: "navigation.reload", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Reload explicit tabID." },
    OperationSpec { name: "navigation.stop", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Stop active load on explicit tabID." },
    OperationSpec { name: "browser.snapshot", namespace: "browser", mutating: false, risk: RiskTier::Auto, description: "Capture generation-aware snapshot with @eN refs." },
    OperationSpec { name: "browser.find", namespace: "browser", mutating: false, risk: RiskTier::Auto, description: "Search the latest snapshot for matching elements and refs." },
    OperationSpec { name: "browser.get_info", namespace: "browser", mutating: false, risk: RiskTier::Auto, description: "Get URL, title, loading state, and generation of tabID." },
    OperationSpec { name: "browser.get_url", namespace: "browser", mutating: false, risk: RiskTier::Auto, description: "Get current URL of tabID." },
    OperationSpec { name: "browser.console", namespace: "browser", mutating: false, risk: RiskTier::Auto, description: "Read bounded console log/error ring buffer for tabID." },
    OperationSpec { name: "browser.frames", namespace: "browser", mutating: false, risk: RiskTier::Auto, description: "List main and child frames for tabID." },
    OperationSpec { name: "browser.network.list", namespace: "browser", mutating: false, risk: RiskTier::Auto, description: "List bounded request metadata (no cookies or auth headers)." },
    OperationSpec { name: "browser.network.get", namespace: "browser", mutating: false, risk: RiskTier::Auto, description: "Get metadata for one recorded request ID (no credentials)." },
    OperationSpec { name: "browser.screenshot", namespace: "browser", mutating: false, risk: RiskTier::Auto, description: "Capture bounded viewport preview image for tabID." },
    OperationSpec { name: "browser.click", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Click current-generation @eN ref on tabID." },
    OperationSpec { name: "browser.fill", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Fill input/textarea/contenteditable ref and verify value." },
    OperationSpec { name: "browser.fill_form", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Batch-fill multiple refs on tabID in one call." },
    OperationSpec { name: "browser.select", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Select dropdown option by value or label." },
    OperationSpec { name: "browser.check", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Check or uncheck checkbox/radio ref." },
    OperationSpec { name: "browser.press", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Dispatch a keyboard key on tabID." },
    OperationSpec { name: "browser.scroll", namespace: "browser", mutating: true, risk: RiskTier::PermissionMode, description: "Scroll tabID vertically by deltaY pixels." },
    OperationSpec { name: "browser.wait", namespace: "browser", mutating: false, risk: RiskTier::Auto, description: "Bounded wait for load, text, selector, or enabled state." },
    OperationSpec { name: "browser.evaluate", namespace: "browser", mutating: true, risk: RiskTier::Restricted, description: "Evaluate JavaScript in authenticated page context (higher-risk)." },
    OperationSpec { name: "files.upload", namespace: "browser", mutating: true, risk: RiskTier::ExplicitApproval, description: "Attach an approved local file to a file input ref." },
];

pub fn lookup(method: &str) -> Option<&'static OperationSpec> {
    CATALOG.iter().find(|op| op.name == method)
}

pub fn search(namespace: Option<&str>, query: Option<&str>) -> Value {
    let ns = namespace.map(|s| s.to_ascii_lowercase());
    let q = query.map(|s| s.to_ascii_lowercase());
    let items: Vec<Value> = CATALOG
        .iter()
        .filter(|op| {
            let ns_ok = ns.as_deref().map_or(true, |n| op.namespace.eq_ignore_ascii_case(n));
            let q_ok = q.as_deref().map_or(true, |needle| {
                op.name.to_ascii_lowercase().contains(needle)
                    || op.description.to_ascii_lowercase().contains(needle)
            });
            ns_ok && q_ok
        })
        .map(OperationSpec::to_json)
        .collect();
    json!({ "count": items.len(), "operations": items })
}
