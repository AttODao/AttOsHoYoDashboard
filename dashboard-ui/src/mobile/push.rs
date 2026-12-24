//! Platform-free view of the UnifiedPush state and Push Health diagnostics that the Kotlin
//! side (`AhdPush`) reports, plus live test-push response mapping.
use serde::Deserialize;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub(crate) struct PushState {
    /// The "receive instantly" switch.
    #[serde(default)]
    pub(crate) wanted: bool,
    /// off, no_distributor, waiting, registering, active or failed.
    #[serde(default)]
    status: String,
    /// Why registration failed: "rejected" (endpoint refused by the server), "server",
    /// "unregistered" or a distributor reason such as "NETWORK".
    #[serde(default)]
    reason: String,
    /// The distributor app's name.
    #[serde(default)]
    distributor: Option<String>,
}

impl PushState {
    pub(crate) fn from_json(text: Option<&str>) -> Self {
        text.and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default()
    }

    /// The status line under the switch: catalog key, `{app}` value and CSS class.
    pub(crate) fn line(&self) -> Option<(&'static str, String, &'static str)> {
        let app = self.distributor.clone().unwrap_or_default();
        match self.status.as_str() {
            _ if !self.wanted => None,
            "no_distributor" => Some(("notifications.device_push_no_distributor", app, "warning")),
            "registering" => Some(("notifications.device_push_pending", app, "")),
            "active" => Some(("notifications.device_push_active", app, "status")),
            "failed" if self.reason == "rejected" => {
                Some(("notifications.device_push_rejected", app, "warning"))
            }
            "failed" => Some(("notifications.device_push_failed", app, "warning")),
            // Waiting for the server registration, which has its own line above.
            _ => None,
        }
    }
}

/// Snapshot reported by `AhdPush.diagnosticsJson(context)` for the Push Health card.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub(crate) struct PushDiagnostics {
    #[serde(default)]
    pub(crate) permission_granted: bool,
    #[serde(default)]
    pub(crate) battery_unrestricted: bool,
    #[serde(default)]
    pub(crate) device_registered: bool,
    #[serde(default)]
    pub(crate) has_device_token: bool,
    #[serde(default)]
    pub(crate) push_wanted: bool,
    #[serde(default)]
    pub(crate) push_status: String,
    #[serde(default)]
    pub(crate) push_reason: String,
    #[serde(default)]
    pub(crate) distributor: Option<String>,
    #[serde(default)]
    pub(crate) pending_endpoint: bool,
    #[serde(default)]
    pub(crate) last_push_at_ms: i64,
    #[serde(default)]
    pub(crate) last_poll_at_ms: i64,
}

impl PushDiagnostics {
    pub(crate) fn from_json(text: Option<&str>) -> Self {
        text.and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default()
    }
}

/// Response of `POST /api/v1/me/notifications/app-devices/{id}/test`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub(crate) struct TestPushResult {
    #[serde(default)]
    pub(crate) delivered_to_fcm: bool,
    #[serde(default)]
    pub(crate) push_state: String,
    #[serde(default)]
    pub(crate) error: Option<String>,
}

impl TestPushResult {
    /// Maps the live test probe to a localized UI status key and level (zero raw error codes).
    pub(crate) fn status_message(&self) -> (&'static str, &'static str) {
        if self.delivered_to_fcm {
            return ("notifications.push_health_test_ok", "success");
        }
        match self.push_state.as_str() {
            "none" => ("notifications.push_health_test_none", "error"),
            "gone" => ("notifications.push_health_test_gone", "error"),
            _ => ("notifications.push_health_test_failed", "error"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_explains_every_push_state() {
        let state = |json: &str| PushState::from_json(Some(json));
        assert_eq!(PushState::from_json(None), PushState::default());
        assert_eq!(PushState::from_json(Some("not json")), PushState::default());
        assert_eq!(state(r#"{"wanted":false,"status":"off"}"#).line(), None);
        assert_eq!(
            state(r#"{"wanted":true,"status":"no_distributor"}"#).line(),
            Some((
                "notifications.device_push_no_distributor",
                String::new(),
                "warning"
            ))
        );
        assert_eq!(
            state(r#"{"wanted":true,"status":"registering","distributor":"ntfy"}"#).line(),
            Some(("notifications.device_push_pending", "ntfy".into(), ""))
        );
        assert_eq!(
            state(r#"{"wanted":true,"status":"active","distributor":"ntfy"}"#).line(),
            Some(("notifications.device_push_active", "ntfy".into(), "status"))
        );
        assert_eq!(
            state(r#"{"wanted":true,"status":"failed","reason":"rejected","distributor":"ntfy"}"#)
                .line()
                .map(|line| line.0),
            Some("notifications.device_push_rejected")
        );
        assert_eq!(
            state(r#"{"wanted":true,"status":"failed","reason":"NETWORK"}"#)
                .line()
                .map(|line| line.0),
            Some("notifications.device_push_failed")
        );
        assert_eq!(state(r#"{"wanted":true,"status":"waiting"}"#).line(), None);
        // A switched-off state never shows a stale failure.
        assert_eq!(state(r#"{"wanted":false,"status":"failed"}"#).line(), None);
    }

    #[test]
    fn push_diagnostics_and_test_results_parse_and_map_cleanly() {
        let diag = PushDiagnostics::from_json(Some(
            r#"{"permission_granted":true,"battery_unrestricted":false,"device_registered":true,"has_device_token":true,"push_wanted":true,"push_status":"active","push_reason":"","distributor":"Google","pending_endpoint":false,"last_push_at_ms":1700000000000,"last_poll_at_ms":1700000001000}"#,
        ));
        assert!(diag.permission_granted);
        assert!(!diag.battery_unrestricted);
        assert!(diag.device_registered);
        assert!(diag.has_device_token);
        assert_eq!(diag.distributor.as_deref(), Some("Google"));
        assert_eq!(diag.last_push_at_ms, 1_700_000_000_000);
        assert_eq!(PushDiagnostics::from_json(None), PushDiagnostics::default());

        assert_eq!(
            TestPushResult {
                delivered_to_fcm: true,
                push_state: "ok".into(),
                error: None,
            }
            .status_message(),
            ("notifications.push_health_test_ok", "success")
        );
        assert_eq!(
            TestPushResult {
                delivered_to_fcm: false,
                push_state: "none".into(),
                error: Some("no_subscription".into()),
            }
            .status_message(),
            ("notifications.push_health_test_none", "error")
        );
        assert_eq!(
            TestPushResult {
                delivered_to_fcm: false,
                push_state: "gone".into(),
                error: Some("http_410".into()),
            }
            .status_message(),
            ("notifications.push_health_test_gone", "error")
        );
        assert_eq!(
            TestPushResult {
                delivered_to_fcm: false,
                push_state: "failing".into(),
                error: Some("http_503".into()),
            }
            .status_message(),
            ("notifications.push_health_test_failed", "error")
        );
    }
}
