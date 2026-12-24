//! This device's notification switch, permission, server registration, UnifiedPush
//! ("receive instantly") switch, and concise Push Health diagnostics card.
use super::icons::{Status, StatusMark};
use crate::app::{
    actions::{handle_api_error_for, spawn_action},
    device_notifications::{Server, use_device_context},
    display::relative_age,
    preferences::use_preferences,
    state::{AppState, generation_matches, set_status},
};
use crate::{
    components::{Button, ButtonVariant},
    mobile::{
        notify,
        push::{PushDiagnostics, TestPushResult},
        reminders::{Outgoing, TEST_NOTIFICATION_ID},
    },
};
use dioxus::prelude::*;
use serde_json::{Value, json};

#[component]
pub(super) fn DeviceNotificationsCard(state: Signal<AppState>) -> Element {
    let ui = use_preferences();
    let mut device = use_device_context();
    let enabled = device.settings.read().enabled;
    let server = (device.server)();
    let push = (device.push)();
    let diag = (device.diagnostics)();
    let push_line = push.line();
    rsx! {
        section { class: "panel page-stack",
            h3 { {ui.text("notifications.device_title")} }
            label { class: "check",
                input { id: "device-notifications-enabled", r#type: "checkbox", checked: enabled, onchange: move |event| {
                    let on = event.checked();
                    device.settings.write().enabled = on;
                    device.save();
                    if on && !notify::permission_granted() { notify::request_permission(); }
                } }
                span { {ui.text("notifications.device_enabled")} }
            }
            if enabled && !(device.granted)() {
                p { class: "warning", role: "status", {ui.text("notifications.device_permission_denied")} }
                div { class: "button-row",
                    Button { r#type: "button", onclick: move |_| notify::request_permission(), {ui.text("notifications.device_request_permission")} }
                    Button { r#type: "button", variant: ButtonVariant::Secondary, onclick: move |_| notify::open_settings(), {ui.text("notifications.device_open_settings")} }
                }
            }
            if enabled {
                match server {
                    Server::Active => rsx! { p { class: "state-note", role: "status", StatusMark { status: Status::Done, text: ui.text("notifications.device_server_active").to_owned() } } },
                    Server::Registering => rsx! { p { class: "state-note", role: "status", StatusMark { status: Status::Loading, text: ui.text("notifications.device_server_pending").to_owned() } } },
                    Server::Failed => rsx! { p { class: "warning", role: "status", {ui.text("notifications.device_server_failed")} } },
                    Server::Off => rsx! {},
                }
            }
            // Instant delivery needs the server registration; the inbox poll stays the fallback.
            if enabled && server == Server::Active {
                label { class: "check",
                    input { id: "device-push-enabled", r#type: "checkbox", checked: push.wanted,
                        "aria-describedby": push_line.as_ref().map(|_| "device-push-status"),
                        onchange: move |event| device.set_push(event.checked()) }
                    span { {ui.text("notifications.device_push_enabled")} }
                }
                if let Some((key, app, class)) = push_line.clone() {
                    p { id: "device-push-status", class: class, role: "status", {ui.format(key, &[("app", &app)])} }
                }
            }
            if enabled { p { class: "field-hint", {ui.format("notifications.device_scheduled", &[("count", &(device.upcoming)().to_string())])} } }
            div { class: "button-row",
                Button { r#type: "button", variant: ButtonVariant::Secondary, disabled: !enabled, onclick: move |_| {
                    if !notify::permission_granted() {
                        set_status(state, "notifications.device_permission_denied", "error");
                        notify::request_permission();
                    } else {
                        let entry = Outgoing { id: TEST_NOTIFICATION_ID, at: crate::platform::now_ms() as i64, title: ui.text("notifications.device_test_title").into(), body: ui.text("notifications.device_test_body").into(), tag: String::new() };
                        if notify::show_now(ui.text("notifications.device_channel"), &entry) { set_status(state, "notifications.device_test_sent", "success"); }
                        else { set_status(state, "notifications.device_test_failed", "error"); }
                    }
                }, {ui.text("notifications.device_test")} }
                Button { r#type: "button", variant: ButtonVariant::Secondary, disabled: server != Server::Active, onclick: move |_| {
                    spawn_action(state, move |generation| async move {
                        match crate::api::json::<Value>("POST", "/me/notifications/test", Some(json!({}))).await {
                            Ok(result) if generation_matches(state, generation) => {
                                if result.get("app").and_then(Value::as_bool) == Some(true) {
                                    notify::inbox_poll_now();
                                    set_status(state, "notifications.device_server_test_sent", "success");
                                } else {
                                    set_status(state, "notifications.device_server_test_unregistered", "error");
                                }
                            }
                            Ok(_) => {}
                            Err(error) => handle_api_error_for(state, generation, error),
                        }
                    });
                }, {ui.text("notifications.device_server_test")} }
            }
        }
        if enabled {
            PushHealthCard { state, server, diag }
        }
    }
}

/// Concise closed-app Push Health card: 5 status rows and 4 direct actions, zero prose.
#[component]
fn PushHealthCard(state: Signal<AppState>, server: Server, diag: PushDiagnostics) -> Element {
    let ui = use_preferences();
    let device = use_device_context();
    let (push_mark, push_text) = match diag.push_status.as_str() {
        "active" => {
            let app = diag.distributor.clone().unwrap_or_default();
            (
                Status::Done,
                ui.format("notifications.push_health_registered", &[("app", &app)]),
            )
        }
        "registering" => (
            Status::Loading,
            ui.text("notifications.push_health_registering").to_owned(),
        ),
        "off" => (
            Status::Off,
            ui.text("notifications.push_health_off").to_owned(),
        ),
        _ => (
            Status::Warn,
            ui.text("notifications.push_health_unregistered").to_owned(),
        ),
    };
    let last_push = if diag.last_push_at_ms > 0 {
        let age_secs = ((crate::platform::now_ms() as i64) - diag.last_push_at_ms).max(0) / 1000;
        relative_age(age_secs, ui)
    } else {
        ui.text("notifications.push_health_never").to_owned()
    };
    let can_test = server == Server::Active && device.device_id().is_some();
    rsx! {
        section { id: "push-health-card", class: "panel page-stack",
            h3 { {ui.text("notifications.push_health_title")} }
            dl { class: "metric-list",
                dt { {ui.text("notifications.push_health_registration")} }
                dd { StatusMark { status: push_mark, text: push_text } }
                dt { {ui.text("notifications.push_health_token")} }
                dd {
                    StatusMark {
                        status: if diag.has_device_token { Status::Done } else { Status::Warn },
                        text: ui.text(if diag.has_device_token {
                            "notifications.push_health_issued"
                        } else {
                            "notifications.push_health_missing"
                        }).to_owned(),
                    }
                }
                dt { {ui.text("notifications.push_health_permission")} }
                dd {
                    StatusMark {
                        status: if diag.permission_granted { Status::Done } else { Status::Warn },
                        text: ui.text(if diag.permission_granted {
                            "notifications.push_health_allowed"
                        } else {
                            "notifications.push_health_denied"
                        }).to_owned(),
                    }
                }
                dt { {ui.text("notifications.push_health_battery")} }
                dd {
                    StatusMark {
                        status: if diag.battery_unrestricted { Status::Done } else { Status::Warn },
                        text: ui.text(if diag.battery_unrestricted {
                            "notifications.push_health_unrestricted"
                        } else {
                            "notifications.push_health_optimized"
                        }).to_owned(),
                    }
                }
                dt { {ui.text("notifications.push_health_last_received")} }
                dd { {last_push} }
            }
            div { class: "button-row push-health-actions",
                Button {
                    id: "push-health-test",
                    r#type: "button",
                    disabled: !can_test,
                    onclick: move |_| {
                        let Some(device_id) = device.device_id() else {
                            set_status(state, "notifications.device_server_test_unregistered", "error");
                            return;
                        };
                        spawn_action(state, move |generation| async move {
                            let path = format!("/me/notifications/app-devices/{device_id}/test");
                            match crate::api::json::<TestPushResult>("POST", &path, Some(json!({}))).await {
                                Ok(result) if generation_matches(state, generation) => {
                                    let (key, level) = result.status_message();
                                    set_status(state, key, level);
                                    device.refresh_diagnostics();
                                }
                                Ok(_) => {}
                                Err(error) => handle_api_error_for(state, generation, error),
                            }
                        });
                    },
                    {ui.text("notifications.push_health_test_action")}
                }
                Button {
                    id: "push-health-reregister",
                    r#type: "button",
                    variant: ButtonVariant::Secondary,
                    disabled: server != Server::Active,
                    onclick: move |_| {
                        device.reregister_push();
                        set_status(state, "notifications.push_health_reregistered", "success");
                    },
                    {ui.text("notifications.push_health_reregister_action")}
                }
                if !diag.battery_unrestricted {
                    Button {
                        id: "push-health-battery",
                        r#type: "button",
                        variant: ButtonVariant::Secondary,
                        onclick: move |_| notify::request_battery_unrestricted(),
                        {ui.text("notifications.push_health_battery_action")}
                    }
                }
                Button {
                    id: "push-health-os-settings",
                    r#type: "button",
                    variant: ButtonVariant::Secondary,
                    onclick: move |_| notify::open_settings(),
                    {ui.text("notifications.push_health_os_settings_action")}
                }
            }
        }
    }
}
