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
    /// Current registration stage: fetching_vapid, waiting_distributor, uploading_endpoint,
    /// active, failed, or empty.
    #[serde(default)]
    stage: String,
    /// Why registration failed: "timeout", "auth", "rejected", "server", "network",
    /// "register", "unregistered", "keys", or a distributor reason such as "NETWORK".
    #[serde(default)]
    reason: String,
    /// True while a distributor endpoint is queued for upload to the server.
    #[serde(default)]
    pending_endpoint: bool,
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
            "registering" if self.stage == "uploading_endpoint" || self.pending_endpoint => {
                Some(("notifications.device_push_uploading", app, ""))
            }
            "registering" => Some(("notifications.device_push_pending", app, "")),
            "active" => Some(("notifications.device_push_active", app, "status")),
            "failed" => {
                let key = match self.reason.as_str() {
                    "timeout" => "notifications.device_push_timeout",
                    "auth" => "notifications.device_push_auth_failed",
                    "rejected" => "notifications.device_push_rejected",
                    "server" | "network" | "NETWORK" => "notifications.device_push_unreachable",
                    "unregistered" => "notifications.device_push_unregistered",
                    _ => "notifications.device_push_failed",
                };
                Some((key, app, "warning"))
            }
            // Waiting for the server registration, which has its own line above.
            _ => None,
        }
    }
}

/// Platform-free visual tone for the Push Health registration row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HealthTone {
    Done,
    Loading,
    Off,
    Warn,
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
    pub(crate) push_stage: String,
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

    /// Maps the registration snapshot to a concise Push Health mark tone and catalog key.
    pub(crate) fn registration_status(&self) -> (HealthTone, &'static str) {
        match self.push_status.as_str() {
            "active" => (HealthTone::Done, "notifications.push_health_registered"),
            "registering" if self.push_stage == "uploading_endpoint" || self.pending_endpoint => {
                (HealthTone::Loading, "notifications.push_health_uploading")
            }
            "registering" => (HealthTone::Loading, "notifications.push_health_registering"),
            "off" => (HealthTone::Off, "notifications.push_health_off"),
            "failed" => {
                let key = match self.push_reason.as_str() {
                    "timeout" => "notifications.push_health_failed_timeout",
                    "auth" => "notifications.push_health_failed_auth",
                    "rejected" => "notifications.push_health_failed_rejected",
                    "server" | "network" | "NETWORK" => {
                        "notifications.push_health_failed_unreachable"
                    }
                    "unregistered" => "notifications.push_health_failed_unregistered",
                    _ => "notifications.push_health_failed",
                };
                (HealthTone::Warn, key)
            }
            _ => (HealthTone::Warn, "notifications.push_health_unregistered"),
        }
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
            state(r#"{"wanted":true,"status":"registering","stage":"waiting_distributor","distributor":"Google"}"#).line(),
            Some(("notifications.device_push_pending", "Google".into(), ""))
        );
        assert_eq!(
            state(r#"{"wanted":true,"status":"registering","stage":"uploading_endpoint","pending_endpoint":true,"distributor":"Google"}"#).line(),
            Some(("notifications.device_push_uploading", "Google".into(), ""))
        );
        assert_eq!(
            state(r#"{"wanted":true,"status":"active","distributor":"ntfy"}"#).line(),
            Some(("notifications.device_push_active", "ntfy".into(), "status"))
        );
        for (reason, expected) in [
            ("timeout", "notifications.device_push_timeout"),
            ("auth", "notifications.device_push_auth_failed"),
            ("rejected", "notifications.device_push_rejected"),
            ("server", "notifications.device_push_unreachable"),
            ("network", "notifications.device_push_unreachable"),
            ("NETWORK", "notifications.device_push_unreachable"),
            ("unregistered", "notifications.device_push_unregistered"),
            ("register", "notifications.device_push_failed"),
            ("keys", "notifications.device_push_failed"),
        ] {
            let json = format!(
                r#"{{"wanted":true,"status":"failed","reason":"{reason}","distributor":"Google"}}"#
            );
            assert_eq!(
                state(&json).line().map(|line| (line.0, line.2)),
                Some((expected, "warning")),
                "reason={reason}"
            );
        }
        assert_eq!(state(r#"{"wanted":true,"status":"waiting"}"#).line(), None);
        // A switched-off state never shows a stale failure.
        assert_eq!(state(r#"{"wanted":false,"status":"failed"}"#).line(), None);
    }

    #[test]
    fn push_diagnostics_and_test_results_parse_and_map_cleanly() {
        let diag = PushDiagnostics::from_json(Some(
            r#"{"permission_granted":true,"battery_unrestricted":false,"device_registered":true,"has_device_token":true,"push_wanted":true,"push_status":"active","push_stage":"active","push_reason":"","distributor":"Google","pending_endpoint":false,"last_push_at_ms":1700000000000,"last_poll_at_ms":1700000001000}"#,
        ));
        assert!(diag.permission_granted);
        assert!(!diag.battery_unrestricted);
        assert!(diag.device_registered);
        assert!(diag.has_device_token);
        assert_eq!(diag.push_stage, "active");
        assert_eq!(diag.distributor.as_deref(), Some("Google"));
        assert_eq!(diag.last_push_at_ms, 1_700_000_000_000);
        assert_eq!(
            diag.registration_status(),
            (HealthTone::Done, "notifications.push_health_registered")
        );
        assert_eq!(PushDiagnostics::from_json(None), PushDiagnostics::default());

        // Backward-compatible default when push_stage is omitted.
        let legacy = PushDiagnostics::from_json(Some(
            r#"{"push_status":"registering","pending_endpoint":true}"#,
        ));
        assert_eq!(legacy.push_stage, "");
        assert_eq!(
            legacy.registration_status(),
            (HealthTone::Loading, "notifications.push_health_uploading")
        );

        let waiting = PushDiagnostics::from_json(Some(
            r#"{"push_status":"registering","push_stage":"waiting_distributor","pending_endpoint":false}"#,
        ));
        assert_eq!(
            waiting.registration_status(),
            (HealthTone::Loading, "notifications.push_health_registering")
        );

        let off = PushDiagnostics::from_json(Some(r#"{"push_status":"off"}"#));
        assert_eq!(
            off.registration_status(),
            (HealthTone::Off, "notifications.push_health_off")
        );

        let unreg = PushDiagnostics::from_json(Some(r#"{"push_status":"no_distributor"}"#));
        assert_eq!(
            unreg.registration_status(),
            (HealthTone::Warn, "notifications.push_health_unregistered")
        );

        for (reason, expected) in [
            ("timeout", "notifications.push_health_failed_timeout"),
            ("auth", "notifications.push_health_failed_auth"),
            ("rejected", "notifications.push_health_failed_rejected"),
            ("server", "notifications.push_health_failed_unreachable"),
            ("network", "notifications.push_health_failed_unreachable"),
            ("NETWORK", "notifications.push_health_failed_unreachable"),
            (
                "unregistered",
                "notifications.push_health_failed_unregistered",
            ),
            ("register", "notifications.push_health_failed"),
            ("", "notifications.push_health_failed"),
        ] {
            let json = format!(
                r#"{{"push_status":"failed","push_stage":"failed","push_reason":"{reason}"}}"#
            );
            assert_eq!(
                PushDiagnostics::from_json(Some(&json)).registration_status(),
                (HealthTone::Warn, expected),
                "reason={reason}"
            );
        }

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
