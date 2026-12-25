//! OpenCode-parity server-side browser plugin module.
//! Preserves and builds on top of `src/browser_hub.rs`.

pub mod connection;
pub mod operations;
pub mod permissions;
pub mod rpc;

pub use rpc::BrowserPlugin;

#[cfg(test)]
mod tests {
    use super::connection::{AttachmentRegistry, BrowserTabState, PROTOCOL_VERSION};
    use super::operations::search;
    use super::permissions::{check_operation, PermissionDecision};
    use super::rpc::BrowserPlugin;
    use serde_json::json;

    #[test]
    fn rejects_wrong_protocol_version() {
        let mut reg = AttachmentRegistry::default();
        let res = reg.attach(3, "sess_1".into(), "conn_1".into());
        assert_eq!(res.unwrap_err().0, "VERSION_MISMATCH");
        assert!(reg.attach(PROTOCOL_VERSION, "sess_1".into(), "conn_1".into()).is_ok());
    }

    #[test]
    fn replacement_retires_old_connection() {
        let mut reg = AttachmentRegistry::default();
        reg.attach(4, "sess_1".into(), "conn_old".into()).unwrap();
        let (replaced, active) = reg.attach(4, "sess_1".into(), "conn_new".into()).unwrap();
        assert!(replaced);
        assert_eq!(active, "conn_new");
        // Retired host cannot reclaim ownership.
        let retry = reg.attach(4, "sess_1".into(), "conn_old".into());
        assert_eq!(retry.unwrap_err().0, "REPLACED");
    }

    #[test]
    fn rejects_stale_state_versions() {
        let mut reg = AttachmentRegistry::default();
        reg.attach(4, "sess_1".into(), "conn_1".into()).unwrap();
        let t = vec![BrowserTabState {
            id: "tab_1".into(),
            url: "https://example.com".into(),
            title: "Example".into(),
            active: true,
            loading: false,
            generation: 1,
        }];
        assert_eq!(reg.update_state("sess_1", "conn_1", 2, t.clone()).unwrap(), 2);
        // Duplicate version is idempotent.
        assert_eq!(reg.update_state("sess_1", "conn_1", 2, t.clone()).unwrap(), 2);
        // Older version is rejected.
        assert_eq!(reg.update_state("sess_1", "conn_1", 1, t).unwrap_err().0, "STALE_STATE");
    }

    #[test]
    fn permission_tiers_block_unapproved_evaluate_and_upload() {
        assert_eq!(check_operation("browser.snapshot", &json!({}), false), PermissionDecision::Allow);
        assert!(matches!(
            check_operation("browser.evaluate", &json!({ "script": "1+1" }), false),
            PermissionDecision::Deny { code: "PERMISSION_DENIED", .. }
        ));
        assert_eq!(
            check_operation("browser.evaluate", &json!({ "script": "1+1", "approved": true }), false),
            PermissionDecision::Allow
        );
        assert!(matches!(
            check_operation("files.upload", &json!({ "path": "C:\\test.pdf" }), false),
            PermissionDecision::Deny { code: "UPLOAD_DENIED", .. }
        ));
    }

    #[test]
    fn tools_search_discovers_browser_operations() {
        let res = search(Some("browser"), Some("network"));
        assert!(res["count"].as_u64().unwrap() >= 2);
    }

    #[tokio::test]
    async fn detach_fails_pending_command_without_retry() {
        let plugin = BrowserPlugin::new("http://127.0.0.1:0".into(), "tok".into(), false);
        let p = plugin.clone();
        let router = plugin.router();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        client
            .post(format!("http://127.0.0.1:{port}/plugin/attach"))
            .header("X-Forge-Browser-Token", "tok")
            .json(&json!({ "version": 4, "sessionID": "s1", "connectionID": "c1" }))
            .send()
            .await
            .unwrap();

        let task = tokio::spawn(async move {
            p.execute_command("s1", "req_detach", "tab_1", "browser.click", json!({ "ref": "@e1" }), 5000).await
        });
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;

        client
            .post(format!("http://127.0.0.1:{port}/plugin/detach"))
            .header("X-Forge-Browser-Token", "tok")
            .json(&json!({ "sessionID": "s1", "connectionID": "c1" }))
            .send()
            .await
            .unwrap();

        let res = task.await.unwrap();
        assert_eq!(res["ok"], false);
        assert_eq!(res["error"]["code"], "DETACHED");
    }
}
