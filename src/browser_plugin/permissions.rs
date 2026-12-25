//! Centralized permission policy for browser plugin operations.
//! Separates read-only observation, interactive actions, restricted evaluate, and explicit-approval uploads.

use serde_json::Value;

use super::operations::{lookup, RiskTier};
use crate::browser_hub::{validate_http_url, validate_upload_path};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    Deny { code: &'static str, message: String },
}

pub fn check_operation(method: &str, params: &Value, allow_evaluate: bool) -> PermissionDecision {
    let Some(spec) = lookup(method) else {
        return PermissionDecision::Deny {
            code: "INVALID_PARAMS",
            message: format!("Unknown browser operation: {method}"),
        };
    };

    if matches!(method, "tabs.open" | "navigation.navigate") {
        let url = params["url"].as_str().unwrap_or("");
        if let Err(e) = validate_http_url(url) {
            return PermissionDecision::Deny {
                code: "NAVIGATION_BLOCKED",
                message: e,
            };
        }
    }

    match spec.risk {
        RiskTier::Auto | RiskTier::PermissionMode => PermissionDecision::Allow,
        RiskTier::Restricted => {
            if allow_evaluate || params["approved"] == true {
                PermissionDecision::Allow
            } else {
                PermissionDecision::Deny {
                    code: "PERMISSION_DENIED",
                    message: "browser.evaluate requires restricted permission or explicit approval.".into(),
                }
            }
        }
        RiskTier::ExplicitApproval => {
            if params["approved"] != true {
                return PermissionDecision::Deny {
                    code: "UPLOAD_DENIED",
                    message: format!("{method} requires explicit user approval (approved=true)."),
                };
            }
            if method == "files.upload" {
                let path = params["path"].as_str().unwrap_or("");
                if let Err(e) = validate_upload_path(path) {
                    return PermissionDecision::Deny {
                        code: "UPLOAD_DENIED",
                        message: e,
                    };
                }
            }
            PermissionDecision::Allow
        }
    }
}
