//! Personal notification settings: per-notice choices for this device (app) and the
//! Webhook, reminder times and the Webhook itself, saved together.
use super::common::{
    ConfirmDialog, Field, LoadError, ServerTimeNote, Skeleton, TimePicker, focus_element,
};
use super::icons::{Glyph, Icon, Status, StatusMark};
use crate::app::actions::{handle_api_error_for, spawn_action};
use crate::app::data::{load_admin_notifications, load_notifications};
use crate::app::display::datetime_text;
use crate::app::preferences::use_preferences;
use crate::app::state::{AppState, generation_matches, set_status};
use crate::components::{Button, ButtonVariant};
use crate::models::NotificationChannelView;
use dioxus::prelude::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Personal notice rows in the order the settings page lists them, with their label keys.
/// A row is one notice kind, except the redemption-code rows (see `row_kinds`).
pub(super) const PERSONAL_EVENTS: [(&str, &str); 13] = [
    ("reward_failed", "notifications.event_reward_failed"),
    ("reward_claimed", "notifications.event_reward_claimed"),
    ("code_summary", "notifications.event_code_summary"),
    ("code_action", "notifications.event_code_action"),
    ("cookie_invalid", "notifications.event_cookie_invalid"),
    ("signed_in", "notifications.event_signed_in"),
    ("sign_in_failed", "notifications.event_sign_in_failed"),
    ("resource_near_cap", "notifications.event_resource_near_cap"),
    ("resource_full", "notifications.event_resource_full"),
    ("expeditions_done", "notifications.event_expeditions_done"),
    ("transformer_ready", "notifications.event_transformer_ready"),
    ("daily_unfinished", "notifications.event_daily_unfinished"),
    ("weekly_unfinished", "notifications.event_weekly_unfinished"),
];

/// The notice kinds one row switches together. The code summary row covers both per-run
/// summaries: new codes for notify-only UIDs and the redemption results.
pub(super) fn row_kinds(row: &'static str) -> Vec<&'static str> {
    match row {
        "code_summary" => vec!["code_available", "code_redeemed"],
        "code_action" => vec!["code_action_required"],
        kind => vec![kind],
    }
}

/// The rows this server knows: a row shows only when the loaded choices hold every kind
/// it switches (an older server, which the app may talk to, has no code notices).
fn shown_rows(choices: &BTreeMap<String, bool>) -> Vec<(&'static str, &'static str)> {
    PERSONAL_EVENTS
        .into_iter()
        .filter(|(row, _)| {
            !row.starts_with("code_")
                || row_kinds(row)
                    .iter()
                    .all(|kind| choices.contains_key(*kind))
        })
        .collect()
}

/// A row is on when any of its kinds is on, so a kind switched on elsewhere (an older
/// settings file) never reads as off; switching it sets every kind of the row.
fn row_checked(choices: &BTreeMap<String, bool>, row: &'static str) -> bool {
    row_kinds(row)
        .iter()
        .any(|kind| choices.get(*kind).copied().unwrap_or(false))
}

fn set_row(choices: &mut BTreeMap<String, bool>, row: &'static str, on: bool) {
    for kind in row_kinds(row) {
        choices.insert(kind.to_owned(), on);
    }
}

/// The label of a notice kind (settings file reports name kinds, not rows).
pub(super) fn kind_label(kind: &str) -> Option<&'static str> {
    PERSONAL_EVENTS
        .into_iter()
        .find(|(row, _)| row_kinds(row).contains(&kind))
        .map(|(_, label)| label)
}

/// The icon beside a notice kind (personal and admin), so a row is found by shape before
/// its name is read. Kinds without their own icon get the bell.
pub(super) fn event_icon(kind: &str) -> Icon {
    match kind {
        "reward_failed" => Icon::Warning,
        "reward_claimed" => Icon::Gift,
        "code_summary" | "code_available" | "code_redeemed" => Icon::Code,
        "code_action" | "code_action_required" => Icon::Warning,
        "cookie_invalid" => Icon::Link,
        "signed_in" => Icon::Key,
        "sign_in_failed" => Icon::Lock,
        "resource_near_cap" => Icon::Hourglass,
        "resource_full" => Icon::Resin,
        "realm_currency_full" => Icon::Coin,
        "expeditions_done" => Icon::Flag,
        "transformer_ready" => Icon::Transformer,
        "daily_unfinished" => Icon::Daily,
        "weekly_unfinished" => Icon::Calendar,
        "user_attention" => Icon::User,
        "worker_stalled" => Icon::Clock,
        "deletion_stuck" => Icon::Trash,
        _ => Icon::Bell,
    }
}

/// Strict `1..=24` integer hours for the resin/stamina cap warning.
fn parse_warn_hours(raw: &str) -> Option<i32> {
    raw.trim()
        .parse::<i32>()
        .ok()
        .filter(|hours| (1..=24).contains(hours))
}

/// Strict `HH:MM` (`00..=23` : `00..=59`) clock string matching the server rule.
fn valid_clock(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return false;
    }
    if !(bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit())
    {
        return false;
    }
    let hour = (bytes[0] - b'0') * 10 + (bytes[1] - b'0');
    let minute = (bytes[3] - b'0') * 10 + (bytes[4] - b'0');
    hour < 24 && minute < 60
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ReminderErrors {
    warn_hours: Option<&'static str>,
    daily: Option<&'static str>,
    weekly: Option<&'static str>,
}

impl ReminderErrors {
    fn first_id(self) -> Option<&'static str> {
        if self.warn_hours.is_some() {
            Some("resin-warn")
        } else if self.daily.is_some() {
            Some("daily-reminder-hour")
        } else if self.weekly.is_some() {
            Some("weekly-reminder-hour")
        } else {
            None
        }
    }
}

fn validate_reminders(warn_raw: &str, daily: &str, weekly: &str) -> (Option<i32>, ReminderErrors) {
    let warn_hours = parse_warn_hours(warn_raw);
    let errors = ReminderErrors {
        warn_hours: warn_hours
            .is_none()
            .then_some("notifications.resin_warn_hours_error"),
        daily: (!valid_clock(daily)).then_some("notifications.reminder_time_error"),
        weekly: (!valid_clock(weekly)).then_some("notifications.reminder_time_error"),
    };
    (warn_hours, errors)
}

/// The personal settings as the form holds them.
#[derive(Clone)]
struct PersonalForm {
    format: String,
    language: String,
    events: BTreeMap<String, bool>,
    app_events: BTreeMap<String, bool>,
    warn_hours: i32,
    daily: String,
    weekly: String,
}

/// `PUT /me/notifications` body. `webhook_url`: `None` keeps the stored URL. Only the app
/// sends `app_events`; the web never shows them, so it leaves the stored choices alone.
fn personal_payload(form: &PersonalForm, webhook_url: Option<Value>, app: bool) -> Value {
    let mut payload = json!({
        "webhook_format": form.format,
        "language": form.language,
        "events": form.events,
        "resin_warn_hours": form.warn_hours,
        "daily_reminder_time": form.daily,
        "weekly_reminder_time": form.weekly,
    });
    if app {
        payload["app_events"] = json!(form.app_events);
    }
    if let Some(url) = webhook_url {
        payload["webhook_url"] = url;
    }
    payload
}

/// Removes only the stored personal webhook URL without committing unsaved form edits.
fn remove_personal_webhook_payload(
    view: &crate::models::PersonalNotificationView,
    app: bool,
) -> Value {
    let stored = PersonalForm {
        format: view.channel.webhook_format.clone(),
        language: view.channel.language.clone(),
        events: view.channel.events.clone(),
        app_events: view.app_events.clone(),
        warn_hours: view.resin_warn_hours,
        daily: view.daily_reminder_time.clone(),
        weekly: view.weekly_reminder_time.clone(),
    };
    personal_payload(&stored, Some(Value::Null), app)
}

/// Removes only the stored admin webhook URL without committing unsaved form edits.
fn remove_admin_webhook_payload(view: &NotificationChannelView) -> Value {
    json!({
        "webhook_url": null,
        "webhook_format": view.webhook_format,
        "language": view.language,
        "events": view.events,
    })
}

#[component]
pub(super) fn NotificationsPage(state: Signal<AppState>) -> Element {
    let ui = use_preferences();
    let device = {
        #[cfg(feature = "mobile")]
        {
            rsx! { super::device_notifications::DeviceNotificationsCard { state } }
        }
        #[cfg(not(feature = "mobile"))]
        {
            rsx! {}
        }
    };
    rsx! {
        // The choices across the row, reminders and the Webhook side by side, one Save for all.
        div { class: "settings-grid",
            h2 { {ui.text("notifications.personal_title")} }
            {device}
            if let Some(error) = state.read().notifications_error.clone() {
                div { class: "wide", LoadError { state, message: ui.text(&error) } }
            }
            if let Some(view) = state.read().notifications.clone() {
                PersonalChannelCard { state, view }
            } else if state.read().notifications_error.is_none() {
                section { class: "panel wide", Skeleton { label: ui.text("notifications.loading"), rows: 4 } }
            }
        }
    }
}

#[component]
fn PersonalChannelCard(
    state: Signal<AppState>,
    view: crate::models::PersonalNotificationView,
) -> Element {
    let ui = use_preferences();
    #[cfg(feature = "mobile")]
    let device = crate::app::device_notifications::use_device_context();
    let mut webhook_input = use_signal(String::new);
    let mut format = use_signal(|| view.channel.webhook_format.clone());
    let mut language = use_signal(|| view.channel.language.clone());
    let events = use_signal(|| view.channel.events.clone());
    let app_events = use_signal(|| view.app_events.clone());
    // The device-only predicted reminder without a server notice (see `EventMatrix`).
    let realm = use_signal(|| {
        #[cfg(feature = "mobile")]
        {
            device.settings.peek().realm_currency_full
        }
        #[cfg(not(feature = "mobile"))]
        {
            false
        }
    });
    let mut warn_hours_input = use_signal(|| view.resin_warn_hours.to_string());
    let daily = use_signal(|| view.daily_reminder_time.clone());
    let weekly = use_signal(|| view.weekly_reminder_time.clone());
    let mut errors = use_signal(ReminderErrors::default);
    let mut confirming_remove = use_signal(|| false);
    let stored_view = view.clone();
    let offset = state
        .read()
        .server
        .as_ref()
        .map(|server| server.timezone_offset.clone());
    let zone = state
        .read()
        .server
        .as_ref()
        .and_then(|server| server.timezone.clone());
    let mut validate_and_form = move || -> Option<PersonalForm> {
        let daily_value = daily();
        let weekly_value = weekly();
        let (warn_hours, next_errors) =
            validate_reminders(&warn_hours_input(), &daily_value, &weekly_value);
        if let Some(first_id) = next_errors.first_id() {
            errors.set(next_errors);
            focus_element(first_id);
            return None;
        }
        errors.set(ReminderErrors::default());
        Some(PersonalForm {
            format: format(),
            language: language(),
            events: events(),
            app_events: app_events(),
            warn_hours: warn_hours?,
            daily: daily_value,
            weekly: weekly_value,
        })
    };
    // Saved device choices also steer this device's predicted reminders (expeditions,
    // transformer, realm currency); the resource cap is only the server's notice.
    let follow_device = move |_chosen: &PersonalForm| {
        #[cfg(feature = "mobile")]
        {
            let mut device = device;
            device
                .settings
                .write()
                .follow_choices(&_chosen.app_events, realm());
            device.save();
        }
        let _ = realm;
    };
    let configured = view.channel.webhook_configured;
    let hint = view.channel.webhook_hint.clone();
    let last_at = view.channel.last_delivery_at.clone();
    let last_ok = view.channel.last_delivery_ok;
    let reminder_errors = errors();
    rsx! {
        section { class: "panel page-stack wide",
            h3 { {ui.text("notifications.events")} }
            if crate::platform::APP {
                EventMatrix { events, app_events, realm }
            } else {
                div { class: "event-list",
                    for (kind, label) in shown_rows(&events()) {
                        EventToggle { key: "{kind}", kind, label, events }
                    }
                }
            }
        }
        section { class: "panel page-stack",
            h3 { {ui.text("notifications.reminders")} }
            div { class: "form-grid",
                Field { id: "resin-warn", label: ui.text("notifications.resin_warn_hours"),
                    input { id: "resin-warn", r#type: "number", min: "1", max: "24",
                        "aria-invalid": reminder_errors.warn_hours.is_some().then_some("true"),
                        "aria-describedby": reminder_errors.warn_hours.is_some().then_some("resin-warn-error"),
                        value: "{warn_hours_input}",
                        oninput: move |event| {
                            warn_hours_input.set(event.value());
                            errors.write().warn_hours = None;
                        },
                    }
                    if let Some(key) = reminder_errors.warn_hours {
                        p { id: "resin-warn-error", class: "field-error", role: "alert", {ui.text(key)} }
                    }
                }
                fieldset { class: "time-field", id: "daily-reminder",
                    legend { {ui.text("notifications.daily_reminder_time")} }
                    TimePicker {
                        hour_id: "daily-reminder-hour".to_owned(),
                        minute_id: "daily-reminder-minute".to_owned(),
                        value: daily,
                        describedby: Some(if reminder_errors.daily.is_some() {
                            "daily-reminder-timezone daily-reminder-error".to_owned()
                        } else {
                            "daily-reminder-timezone".to_owned()
                        }),
                        onchange: move |_| errors.write().daily = None,
                    }
                    ServerTimeNote {
                        id: "daily-reminder-timezone".to_owned(),
                        time: daily(),
                        offset: offset.clone(),
                        zone: zone.clone(),
                    }
                    if let Some(key) = reminder_errors.daily {
                        p { id: "daily-reminder-error", class: "field-error", role: "alert", {ui.text(key)} }
                    }
                }
                fieldset { class: "time-field", id: "weekly-reminder",
                    legend { {ui.text("notifications.weekly_reminder_time")} }
                    TimePicker {
                        hour_id: "weekly-reminder-hour".to_owned(),
                        minute_id: "weekly-reminder-minute".to_owned(),
                        value: weekly,
                        describedby: Some(if reminder_errors.weekly.is_some() {
                            "weekly-reminder-timezone weekly-reminder-error".to_owned()
                        } else {
                            "weekly-reminder-timezone".to_owned()
                        }),
                        onchange: move |_| errors.write().weekly = None,
                    }
                    ServerTimeNote {
                        id: "weekly-reminder-timezone".to_owned(),
                        time: weekly(),
                        offset: offset.clone(),
                        zone: zone.clone(),
                    }
                    if let Some(key) = reminder_errors.weekly {
                        p { id: "weekly-reminder-error", class: "field-error", role: "alert", {ui.text(key)} }
                    }
                }
            }
        }
        section { class: "panel page-stack",
            h3 { {ui.text("notifications.webhook")} }
            dl { class: "metric-list",
                dt { {ui.text("notifications.current_webhook")} }
                dd {
                    if configured { span { {hint.unwrap_or_default()} } }
                    else { {ui.text("notifications.not_configured")} }
                }
                if let Some(ok) = last_ok {
                    dt { {ui.text("notifications.last_delivery")} }
                    dd {
                        {datetime_text(last_at.as_deref(), ui)} " · "
                        StatusMark {
                            status: if ok { Status::Done } else { Status::Failed },
                            text: ui.text(if ok { "notifications.delivery_ok" } else { "notifications.delivery_failed" }).to_owned(),
                        }
                    }
                }
            }
            Field { id: "webhook-url", label: ui.text("notifications.webhook_url"),
                input { id: "webhook-url", r#type: "url", autocomplete: "off",
                    placeholder: "https://discord.com/api/webhooks/…",
                    "aria-describedby": if configured { Some("webhook-url-hint") } else { None },
                    value: "{webhook_input}", oninput: move |event| webhook_input.set(event.value()),
                }
                // Prevents losing the stored URL by mistake: an empty field keeps it.
                if configured { p { id: "webhook-url-hint", class: "field-hint", {ui.text("notifications.webhook_url_hint")} } }
            }
            div { class: "form-grid",
                Field { id: "webhook-format", label: ui.text("notifications.format"),
                    select { id: "webhook-format", value: "{format}", onchange: move |event| format.set(event.value()),
                        option { value: "discord", "Discord" }
                        option { value: "json", {ui.text("notifications.format_json")} }
                    }
                }
                Field { id: "webhook-language", label: ui.text("notifications.language"),
                    select { id: "webhook-language", value: "{language}", onchange: move |event| language.set(event.value()),
                        option { value: "ja", {ui.text("language.japanese")} }
                        option { value: "en", {ui.text("language.english")} }
                    }
                }
            }
            div { class: "button-row",
                if configured {
                    Button { variant: ButtonVariant::Destructive, r#type: "button", onclick: move |_| confirming_remove.set(true), {ui.text("notifications.remove_webhook")} }
                }
                Button { variant: ButtonVariant::Secondary, r#type: "button", disabled: !configured, onclick: move |_| {
                    spawn_action(state, move |generation| async move {
                        match crate::api::json::<serde_json::Value>("POST", "/me/notifications/test", Some(json!({}))).await {
                            Ok(result) if generation_matches(state, generation) => {
                                let key = match result.get("webhook").and_then(Value::as_str) {
                                    Some("sent") => "notifications.test_sent",
                                    Some("failed") => "notifications.test_failed",
                                    _ => "notifications.test_not_configured",
                                };
                                set_status(state, key, if result.get("webhook").and_then(Value::as_str) == Some("sent") { "success" } else { "error" });
                                load_notifications(state).await;
                            }
                            Ok(_) => {}
                            Err(error) => handle_api_error_for(state, generation, error),
                        }
                    });
                }, {ui.text("notifications.test")} }
            }
        }
        if confirming_remove() {
            ConfirmDialog {
                id: "remove-webhook-dialog".to_owned(),
                title: ui.text("notifications.remove_webhook"),
                message: ui.text("notifications.remove_webhook_confirm").to_owned(),
                confirm: ui.text("notifications.remove_webhook").to_owned(),
                danger: true,
                onclose: move |_| confirming_remove.set(false),
                onconfirm: {
                    let stored_view = stored_view.clone();
                    move |_| {
                        confirming_remove.set(false);
                        let payload = remove_personal_webhook_payload(&stored_view, crate::platform::APP);
                        spawn_action(state, move |generation| async move {
                            match crate::api::send("PUT", "/me/notifications", Some(payload)).await {
                                Ok(()) if generation_matches(state, generation) => {
                                    set_status(state, "notifications.webhook_removed", "success");
                                    load_notifications(state).await;
                                }
                                Ok(()) => {}
                                Err(error) => handle_api_error_for(state, generation, error),
                            }
                        });
                    }
                },
            }
        }
        div { class: "settings-actions wide",
            Button { r#type: "button", onclick: {
                move |_| {
                    let Some(chosen) = validate_and_form() else { return; };
                    let typed = webhook_input().trim().to_owned();
                    let webhook_url = (!typed.is_empty()).then_some(Value::String(typed));
                    let payload = personal_payload(&chosen, webhook_url, crate::platform::APP);
                    let mut webhook_input = webhook_input;
                    spawn_action(state, move |generation| async move {
                        match crate::api::send("PUT", "/me/notifications", Some(payload)).await {
                            Ok(()) if generation_matches(state, generation) => {
                                follow_device(&chosen);
                                set_status(state, "notifications.saved", "success");
                                webhook_input.set(String::new());
                                load_notifications(state).await;
                            }
                            Ok(()) => {}
                            Err(error) => handle_api_error_for(state, generation, error),
                        }
                    });
                }
            }, {ui.text("notifications.save")} }
        }
    }
}

/// App only: one row per notice with this device's and the Webhook's choice side by side.
/// The device column is the account's app inbox choice (`app_events`); the realm currency
/// row has no server notice, so it is only this device's predicted reminder, and the
/// resource cap row is only the server notice (the device does not predict it).
#[component]
fn EventMatrix(
    events: Signal<BTreeMap<String, bool>>,
    app_events: Signal<BTreeMap<String, bool>>,
    realm: Signal<bool>,
) -> Element {
    let ui = use_preferences();
    rsx! {
        table { class: "event-matrix",
            thead { tr {
                th { scope: "col", {ui.text("notifications.column_event")} }
                th { id: "event-column-device", scope: "col", {ui.text("notifications.column_device")} }
                th { id: "event-column-webhook", scope: "col", {ui.text("notifications.column_webhook")} }
            } }
            tbody {
                for (kind, label) in shown_rows(&events()) {
                    tr { key: "{kind}",
                        th { id: "event-name-{kind}", scope: "row",
                            span { class: "event-name", Glyph { icon: event_icon(kind) } {ui.text(label)} }
                        }
                        td { MatrixCheck { id: format!("app-event-{kind}"), kind, column: "event-column-device", choices: app_events } }
                        td { MatrixCheck { id: format!("event-{kind}"), kind, column: "event-column-webhook", choices: events } }
                    }
                    if kind == "resource_full" {
                        tr { key: "{kind}-realm",
                            th { id: "event-name-realm_currency_full", scope: "row",
                                span { class: "event-name", Glyph { icon: event_icon("realm_currency_full") } {ui.text("notifications.device_kind_realm_currency")} }
                            }
                            td {
                                label { class: "matrix-check",
                                    input { id: "device-kind-realm_currency_full", r#type: "checkbox", checked: realm(),
                                        "aria-labelledby": "event-name-realm_currency_full event-column-device",
                                        onchange: move |event| { let mut realm = realm; realm.set(event.checked()); },
                                    }
                                }
                            }
                            td {}
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn MatrixCheck(
    id: String,
    kind: &'static str,
    column: &'static str,
    mut choices: Signal<BTreeMap<String, bool>>,
) -> Element {
    let checked = row_checked(&choices(), kind);
    rsx! {
        label { class: "matrix-check",
            input { id, r#type: "checkbox", checked, "aria-labelledby": "event-name-{kind} {column}",
                onchange: move |event| {
                    let mut next = choices();
                    set_row(&mut next, kind, event.checked());
                    choices.set(next);
                }
            }
        }
    }
}

#[component]
fn EventToggle(
    kind: &'static str,
    label: &'static str,
    mut events: Signal<BTreeMap<String, bool>>,
) -> Element {
    let ui = use_preferences();
    let id = format!("event-{kind}");
    let checked = row_checked(&events(), kind);
    rsx! {
        label { class: "check",
            input { id: "{id}", r#type: "checkbox", checked, onchange: move |event| {
                let mut next = events();
                set_row(&mut next, kind, event.checked());
                events.set(next);
            } }
            Glyph { icon: event_icon(kind) }
            span { {ui.text(label)} }
        }
    }
}

#[component]
fn AdminEventToggles(events: Signal<BTreeMap<String, bool>>) -> Element {
    rsx! {
        EventToggle { kind: "user_attention", label: "notifications.event_user_attention", events }
        EventToggle { kind: "worker_stalled", label: "notifications.event_worker_stalled", events }
        EventToggle { kind: "deletion_stuck", label: "notifications.event_deletion_stuck", events }
        EventToggle { kind: "sign_in_failed", label: "notifications.event_sign_in_failed", events }
        EventToggle { kind: "signed_in", label: "notifications.event_signed_in", events }
    }
}

/// Shown inside the administration page; shares the save/test flow.
#[component]
pub(crate) fn AdminChannelCard(state: Signal<AppState>) -> Element {
    let ui = use_preferences();
    rsx! {
        super::common::Card { title: ui.text("notifications.admin_title"),
            if let Some(error) = state.read().admin_notifications_error.clone() {
                LoadError { state, message: ui.text(&error) }
            } else if let Some(view) = state.read().admin_notifications.clone() {
                AdminEditor { state, view }
            } else {
                Skeleton { label: ui.text("notifications.loading"), rows: 4 }
            }
        }
    }
}

#[component]
fn AdminEditor(state: Signal<AppState>, view: NotificationChannelView) -> Element {
    let ui = use_preferences();
    let mut webhook_input = use_signal(String::new);
    let mut format = use_signal(|| view.webhook_format.clone());
    let mut language = use_signal(|| view.language.clone());
    let events = use_signal(|| view.events.clone());
    let configured = view.webhook_configured;
    let hint = view.webhook_hint.clone();
    let stored_view = view.clone();
    let mut confirming_remove = use_signal(|| false);
    rsx! {
        div { class: "form-stack",
            dl { class: "metric-list",
                dt { {ui.text("notifications.current_webhook")} }
                dd {
                    if configured { span { {hint.unwrap_or_default()} } }
                    else { {ui.text("notifications.not_configured")} }
                }
            }
            Field { id: "admin-webhook-url", label: ui.text("notifications.webhook_url"),
                input { id: "admin-webhook-url", r#type: "url", autocomplete: "off", value: "{webhook_input}", oninput: move |event| webhook_input.set(event.value()) }
            }
            div { class: "form-grid",
                Field { id: "admin-webhook-format", label: ui.text("notifications.format"),
                    select { id: "admin-webhook-format", value: "{format}", onchange: move |event| format.set(event.value()),
                        option { value: "discord", "Discord" }
                        option { value: "json", {ui.text("notifications.format_json")} }
                    }
                }
                Field { id: "admin-webhook-language", label: ui.text("notifications.language"),
                    select { id: "admin-webhook-language", value: "{language}", onchange: move |event| language.set(event.value()),
                        option { value: "ja", {ui.text("language.japanese")} }
                        option { value: "en", {ui.text("language.english")} }
                    }
                }
            }
            div { class: "event-list",
                AdminEventToggles { events }
            }
            div { class: "button-row",
                Button { r#type: "button", onclick: move |_| {
                    let typed = webhook_input().trim().to_owned();
                    let send_webhook = !typed.is_empty();
                    let mut payload = json!({
                        "webhook_format": format(),
                        "language": language(),
                        "events": events(),
                    });
                    if send_webhook { payload["webhook_url"] = Value::String(typed); }
                    let mut webhook_input = webhook_input;
                    spawn_action(state, move |generation| async move {
                        match crate::api::send("PUT", "/admin/notifications", Some(payload)).await {
                            Ok(()) if generation_matches(state, generation) => {
                                set_status(state, "notifications.saved", "success");
                                webhook_input.set(String::new());
                                load_admin_notifications(state).await;
                            }
                            Ok(()) => {}
                            Err(error) => handle_api_error_for(state, generation, error),
                        }
                    });
                }, {ui.text("notifications.save")} }
                if configured {
                    Button { variant: ButtonVariant::Destructive, r#type: "button", onclick: move |_| confirming_remove.set(true), {ui.text("notifications.remove_webhook")} }
                }
                Button { variant: ButtonVariant::Secondary, r#type: "button", disabled: !configured, onclick: move |_| {
                    spawn_action(state, move |generation| async move {
                        match crate::api::json::<serde_json::Value>("POST", "/admin/notifications/test", Some(json!({}))).await {
                            Ok(result) if generation_matches(state, generation) => {
                                let key = match result.get("webhook").and_then(Value::as_str) {
                                    Some("sent") => "notifications.test_sent",
                                    Some("failed") => "notifications.test_failed",
                                    _ => "notifications.test_not_configured",
                                };
                                set_status(state, key, if result.get("webhook").and_then(Value::as_str) == Some("sent") { "success" } else { "error" });
                                load_admin_notifications(state).await;
                            }
                            Ok(_) => {}
                            Err(error) => handle_api_error_for(state, generation, error),
                        }
                    });
                }, {ui.text("notifications.test")} }
            }
        }
        if confirming_remove() {
            ConfirmDialog {
                id: "admin-remove-webhook-dialog".to_owned(),
                title: ui.text("notifications.remove_webhook"),
                message: ui.text("notifications.remove_webhook_confirm").to_owned(),
                confirm: ui.text("notifications.remove_webhook").to_owned(),
                danger: true,
                onclose: move |_| confirming_remove.set(false),
                onconfirm: {
                    let stored_view = stored_view.clone();
                    move |_| {
                        confirming_remove.set(false);
                        let payload = remove_admin_webhook_payload(&stored_view);
                        spawn_action(state, move |generation| async move {
                            match crate::api::send("PUT", "/admin/notifications", Some(payload)).await {
                                Ok(()) if generation_matches(state, generation) => {
                                    set_status(state, "notifications.webhook_removed", "success");
                                    load_admin_notifications(state).await;
                                }
                                Ok(()) => {}
                                Err(error) => handle_api_error_for(state, generation, error),
                            }
                        });
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> PersonalForm {
        PersonalForm {
            format: "discord".into(),
            language: "ja".into(),
            events: BTreeMap::from([("signed_in".into(), true)]),
            app_events: BTreeMap::from([
                ("signed_in".into(), false),
                ("resource_full".into(), true),
            ]),
            warn_hours: 2,
            daily: "21:00".into(),
            weekly: "15:00".into(),
        }
    }

    #[test]
    fn every_listed_notice_kind_has_its_own_icon_and_unknown_kinds_get_the_bell() {
        for (kind, _) in PERSONAL_EVENTS {
            assert_ne!(event_icon(kind), Icon::Bell, "{kind}");
        }
        for kind in [
            "realm_currency_full",
            "user_attention",
            "worker_stalled",
            "deletion_stuck",
        ] {
            assert_ne!(event_icon(kind), Icon::Bell, "{kind}");
        }
        assert_eq!(event_icon("synthetic_kind"), Icon::Bell);
    }

    #[test]
    fn only_the_app_sends_its_device_choices() {
        let web = personal_payload(&form(), None, false);
        assert!(web.get("app_events").is_none());
        assert_eq!(web["events"], json!({"signed_in": true}));
        let app = personal_payload(&form(), None, true);
        assert_eq!(
            app["app_events"],
            json!({"resource_full": true, "signed_in": false})
        );
        assert_eq!(app["events"], json!({"signed_in": true}));
    }

    #[test]
    fn webhook_url_is_kept_replaced_or_removed() {
        assert!(
            personal_payload(&form(), None, true)
                .get("webhook_url")
                .is_none()
        );
        let typed = personal_payload(
            &form(),
            Some(Value::String("https://example.test/h".into())),
            false,
        );
        assert_eq!(typed["webhook_url"], "https://example.test/h");
        assert!(personal_payload(&form(), Some(Value::Null), false)["webhook_url"].is_null());
        assert!(
            personal_payload(&form(), Some(Value::Null), false)
                .as_object()
                .unwrap()
                .contains_key("webhook_url")
        );
    }

    #[test]
    fn code_rows_switch_their_kinds_together_and_need_a_server_that_knows_them() {
        let mut choices = BTreeMap::from([
            ("reward_failed".to_owned(), true),
            ("code_available".to_owned(), false),
            ("code_redeemed".to_owned(), true),
            ("code_action_required".to_owned(), false),
        ]);
        assert!(row_checked(&choices, "code_summary"));
        assert!(!row_checked(&choices, "code_action"));
        set_row(&mut choices, "code_summary", false);
        assert!(!choices["code_available"]);
        assert!(!choices["code_redeemed"]);
        set_row(&mut choices, "code_action", true);
        assert!(choices["code_action_required"]);
        set_row(&mut choices, "reward_failed", false);
        assert!(!choices["reward_failed"]);
        let rows: Vec<_> = shown_rows(&choices)
            .into_iter()
            .map(|(row, _)| row)
            .collect();
        assert_eq!(
            &rows[..4],
            [
                "reward_failed",
                "reward_claimed",
                "code_summary",
                "code_action"
            ]
        );
        // An older server's choices: the code rows stay hidden, the others stay.
        let old = BTreeMap::from([("reward_failed".to_owned(), true)]);
        let rows: Vec<_> = shown_rows(&old).into_iter().map(|(row, _)| row).collect();
        assert_eq!(rows.len(), PERSONAL_EVENTS.len() - 2);
        assert!(!rows.iter().any(|row| row.starts_with("code_")));
        assert_eq!(
            kind_label("code_available"),
            Some("notifications.event_code_summary")
        );
        assert_eq!(
            kind_label("code_redeemed"),
            Some("notifications.event_code_summary")
        );
        assert_eq!(
            kind_label("code_action_required"),
            Some("notifications.event_code_action")
        );
        assert_eq!(
            kind_label("resource_full"),
            Some("notifications.event_resource_full")
        );
        assert_eq!(kind_label("synthetic_kind"), None);
    }

    #[test]
    fn every_personal_notice_is_listed_once() {
        let kinds: std::collections::BTreeSet<_> =
            PERSONAL_EVENTS.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(kinds.len(), PERSONAL_EVENTS.len());
        for (kind, label) in PERSONAL_EVENTS {
            assert_eq!(label, format!("notifications.event_{kind}"));
        }
    }

    #[test]
    fn removing_a_webhook_sends_stored_server_values_only() {
        let personal = crate::models::PersonalNotificationView {
            channel: NotificationChannelView {
                webhook_configured: true,
                webhook_hint: Some("https://example.test/…".into()),
                webhook_format: "discord".into(),
                language: "ja".into(),
                events: BTreeMap::from([("reward_failed".into(), true)]),
                last_delivery_at: None,
                last_delivery_ok: None,
            },
            app_events: BTreeMap::from([("signed_in".into(), true)]),
            resin_warn_hours: 3,
            daily_reminder_time: "21:00".into(),
            weekly_reminder_time: "15:00".into(),
        };
        let web_payload = remove_personal_webhook_payload(&personal, false);
        assert!(web_payload["webhook_url"].is_null());
        assert_eq!(web_payload["resin_warn_hours"], 3);
        assert_eq!(web_payload["daily_reminder_time"], "21:00");
        assert!(web_payload.get("app_events").is_none());
        let app_payload = remove_personal_webhook_payload(&personal, true);
        assert_eq!(app_payload["app_events"], json!({"signed_in": true}));
        let admin_payload = remove_admin_webhook_payload(&personal.channel);
        assert!(admin_payload["webhook_url"].is_null());
        assert_eq!(admin_payload["events"], json!({"reward_failed": true}));
    }

    #[test]
    fn reminder_validation_mirrors_server_rules_and_reports_first_invalid_field() {
        assert_eq!(parse_warn_hours("1"), Some(1));
        assert_eq!(parse_warn_hours(" 24 "), Some(24));
        for bad in ["", "0", "25", "-1", "2.5", "abc"] {
            assert_eq!(parse_warn_hours(bad), None, "{bad}");
        }
        for good in ["00:00", "09:05", "23:59"] {
            assert!(valid_clock(good), "{good}");
        }
        for bad in [
            "", "9:00", "24:00", "25:00", "12:60", "12:0", "ab:cd", "12:00 ",
        ] {
            assert!(!valid_clock(bad), "{bad}");
        }
        let (hours, errors) = validate_reminders("2", "21:00", "15:00");
        assert_eq!(hours, Some(2));
        assert_eq!(errors, ReminderErrors::default());
        assert_eq!(errors.first_id(), None);

        let (hours, errors) = validate_reminders("0", "25:00", "99:00");
        assert_eq!(hours, None);
        assert_eq!(errors.first_id(), Some("resin-warn"));
        assert!(errors.warn_hours.is_some());
        assert!(errors.daily.is_some());
        assert!(errors.weekly.is_some());

        let (hours, errors) = validate_reminders("12", "24:00", "bad");
        assert_eq!(hours, Some(12));
        assert_eq!(errors.first_id(), Some("daily-reminder-hour"));

        let (hours, errors) = validate_reminders("12", "08:00", "bad");
        assert_eq!(hours, Some(12));
        assert_eq!(errors.first_id(), Some("weekly-reminder-hour"));
    }
}
