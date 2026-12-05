use super::common::{Field, HintFold, LoadError, Metric, ModalDialog, StatusMetric};
use super::hoyoverse_login::{Renewal, RenewalSection};
use super::icons::{Glyph, Icon, Status, StatusMark};
use crate::app::actions::{handle_api_error_for, spawn_action};
use crate::app::display::{compact_datetime, datetime_text};
use crate::app::preferences::use_preferences;
use crate::app::session::refresh_gate;
use crate::app::state::{AppState, generation_matches, set_status};
use crate::components::{Button, ButtonVariant};

/// The Cookie names the server requires for a new link.
const REQUIRED_COOKIES: [&str; 3] = ["ltoken_v2", "ltuid_v2", "ltmid_v2"];
const HOYOLAB_HOME: &str = "https://www.hoyolab.com/home";
use dioxus::prelude::*;
use serde_json::{Value, json};

#[component]
pub(super) fn LinkPage(state: Signal<AppState>) -> Element {
    let preferences = use_preferences();
    rsx! {
        div {
            h2 { {preferences.text("shell.hoyolab_link")} }
            CookieCard { state, cards: true }
        }
    }
}

/// The link state, the renewal (HoYoverse login) and the Cookie paste. With `cards` (the
/// settings tab) each part is its own card in the settings grid; onboarding shows them as
/// one column of sections.
#[component]
pub(super) fn CookieCard(state: Signal<AppState>, #[props(default)] cards: bool) -> Element {
    let preferences = use_preferences();
    let mut cookie = use_signal(String::new);
    let hoyolab = state.read().hoyolab.clone();
    let onboarding = state.read().me.as_ref().map(|me| me.onboarding.clone());
    let password_ok = state.read().password_ok();
    let available = hoyolab
        .as_ref()
        .map(|h| h.verification_available)
        .or_else(|| onboarding.as_ref().map(|o| o.verification_available));
    let disabled = !cookie_action_allowed(password_ok, available);
    let stored = hoyolab.as_ref().is_some_and(|h| h.id.is_some());
    let redemption_ready = hoyolab.as_ref().is_none_or(|h| h.redemption_credentials);
    let complete = hoyolab.as_ref().is_some_and(|h| h.setup_complete);
    let raw_status = hoyolab
        .as_ref()
        .map(|h| h.status.clone())
        .or_else(|| onboarding.as_ref().map(|o| o.cookie_status.clone()));
    let step = link_step(available, stored, complete, raw_status.as_deref());
    let status = match raw_status.as_deref() {
        Some("verified") => preferences.text("hoyolab.verified"),
        Some("pending_verification") => preferences.text("hoyolab.pending_verification"),
        Some("not_configured" | "missing") => preferences.text("hoyolab.not_configured"),
        Some("cookie_invalid" | "invalid") => preferences.text("dashboard.invalid"),
        Some("unreadable") => preferences.text("hoyolab.unreadable"),
        Some("storage_unavailable") => preferences.text("hoyolab.storage_unavailable"),
        Some("removed") => preferences.text("hoyolab.removed"),
        Some(_) => preferences.text("dashboard.unknown"),
        None => preferences.text("common.not_fetched"),
    }
    .to_owned();
    // The next useful action carries the primary style: verify a saved cookie, else save.
    let verify_next = step == LinkStep::NeedsVerification;
    // The HoYoverse login is the tab's primary action unless a saved Cookie waits for
    // verification; saving a pasted Cookie never is.
    let verify_variant = if verify_next {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Secondary
    };
    let (step_class, step_key) = step.notice();
    let step_icon = step.icon();
    let status_symbol = link_status(raw_status.as_deref());
    let mut checked = use_signal(|| false);
    let missing = missing_cookies(&cookie());
    let invalid = checked() && !cookie().trim().is_empty() && !missing.is_empty();
    let dropping = stored && checked() && drops_redemption(&cookie(), redemption_ready);
    let mut confirming = use_signal(|| false);
    let removable = stored && raw_status.as_deref() != Some("removed");
    let renewal = Renewal::of(hoyolab.as_ref());
    let (renewal_status, renewal_key) = renewal.mark();
    let linked_uid = hoyolab.as_ref().and_then(|h| h.hoyolab_uid.clone());
    let rejected_at = hoyolab.as_ref().and_then(|h| h.renewal_rejected_at.clone());
    let renewed_at = hoyolab.as_ref().and_then(|h| h.renewed_at.clone());
    // While renewal works, pasting a Cookie is rarely needed: it folds away (Sync stays out).
    let folded = renewal == Renewal::On;
    let consequences = if hoyolab.as_ref().is_some_and(|h| h.renewal_credentials) {
        "hoyolab.remove_consequences_stoken"
    } else {
        "hoyolab.remove_consequences"
    };
    let mut submit = move |_: ()| {
        checked.set(true);
        if disabled
            || state.read().busy
            || !state.read().password_ok()
            || cookie().trim().is_empty()
        {
            return;
        }
        if !missing_cookies(&cookie()).is_empty() {
            super::common::focus_element("hoyolab-cookie");
            return;
        }
        // Keep the pasted value until the server accepts it, so a failed save needs no re-paste.
        spawn_cookie_action(
            state,
            "PUT",
            "/me/hoyolab/cookie",
            json!({"cookie": cookie()}),
            "hoyolab.cookie_save_accepted",
            Some(cookie),
        );
    };
    // The settings tab draws each part as a card; onboarding keeps one column of sections.
    let card = if cards { "panel" } else { "" };
    let state_class = if cards {
        "panel form-stack link-state"
    } else {
        "form-stack link-state"
    };
    let paste_class = if cards {
        "panel paste-section page-stack wide"
    } else {
        "paste-section page-stack"
    };
    let paste_form = rsx! {
        form { class: "form-stack", novalidate: true, onsubmit: move |event| { event.prevent_default(); submit(()); },
            Field { id: "hoyolab-cookie", label: preferences.text("hoyolab.cookie"),
                // Open until a Cookie is stored, and while the stored one lacks the
                // redemption items; otherwise the steps fold away.
                // The steps stay folded; the HoYoverse login above is the usual way.
                HintFold { title: preferences.text("hoyolab.cookie_help_title"),
                    ol { id: "hoyolab-cookie-help", class: "field-hint cookie-steps",
                        li { {preferences.text("hoyolab.cookie_step_login")} " " a { href: HOYOLAB_HOME, target: "_blank", rel: "noopener noreferrer", "www.hoyolab.com" } }
                        li { {preferences.text("hoyolab.cookie_step_devtools")} }
                        li { {preferences.text("hoyolab.cookie_step_copy")} }
                        li { id: "hoyolab-cookie-redemption", {preferences.text("hoyolab.cookie_step_redemption")} }
                        li { {preferences.text("hoyolab.cookie_step_verify")} }
                    }
                }
                textarea { id: "hoyolab-cookie", autocomplete: "off", spellcheck: "false", disabled,
                    placeholder: "ltoken_v2=…; ltuid_v2=…; ltmid_v2=…",
                    "aria-describedby": if invalid { "hoyolab-cookie-help hoyolab-cookie-error" } else if dropping { "hoyolab-cookie-help hoyolab-cookie-redemption-warning" } else { "hoyolab-cookie-help" },
                    "aria-invalid": invalid.then_some("true"),
                    value: "{cookie}", oninput: move |event| cookie.set(event.value()),
                    onblur: move |_| if !cookie().trim().is_empty() { checked.set(true) },
                }
                if invalid {
                    p { id: "hoyolab-cookie-error", class: "field-error",
                        {preferences.format("hoyolab.cookie_missing", &[("names", &missing.join(", "))])}
                    }
                } else if dropping {
                    p { id: "hoyolab-cookie-redemption-warning", class: "warning", role: "status",
                        {preferences.text("hoyolab.cookie_redemption_dropped")}
                    }
                }
            }
            div { class: "button-row",
                Button { variant: ButtonVariant::Secondary, r#type: "submit", disabled: disabled || cookie().trim().is_empty(), {preferences.text("hoyolab.save")} }
                Button { variant: verify_variant, r#type: "button", disabled: disabled || !stored || raw_status.as_deref() == Some("removed"), aria_describedby: verify_next.then_some("hoyolab-step"), onclick: move |_| {
                    if disabled || !stored || !state.read().password_ok() { return; }
                    spawn_cookie_action(state, "POST", "/me/hoyolab/verify", json!({}), "hoyolab.verification_succeeded", None);
                }, {preferences.text("hoyolab.verify")} }
            }
        }
    };
    rsx! {
        div { class: if cards { "settings-grid link-tab link-cards" } else { "form-stack link-tab" },
            if !password_ok { p { class: "warning wide", role: "status", {preferences.text("hoyolab.password_change_required")} } }
            if let Some(error) = state.read().hoyolab_error.clone() { div { class: "wide", LoadError { state, message: preferences.text(&error) } } }
            section { class: state_class,
                // Once verified, the status row below says so: the notice only leads to a next step.
                if password_ok && step != LinkStep::Complete {
                    p { id: "hoyolab-step", class: "notice step-notice {step_class}",
                        Glyph { icon: step_icon }
                        span { {preferences.text(step_key)} }
                    }
                }
                dl { class: "metric-list",
                    StatusMetric { label: preferences.text("hoyolab.cookie_status"), status: status_symbol, text: status }
                    Metric { label: preferences.text("hoyolab.hoyolab_uid"), value: hoyolab.as_ref().and_then(|h| h.hoyolab_uid.clone()).unwrap_or_else(|| preferences.text("common.not_fetched").to_owned()) }
                    Metric { label: preferences.text("hoyolab.verified_at"), value: datetime_text(hoyolab.as_ref().and_then(|h| h.verified_at.as_deref()), preferences) }
                    Metric { label: preferences.text("hoyolab.updated"), value: datetime_text(hoyolab.as_ref().and_then(|h| h.updated_at.as_deref()), preferences) }
                    StatusMetric { label: preferences.text("hoyolab.renewal_status"), status: renewal_status, text: preferences.text(renewal_key).to_owned() }
                    match renewal {
                        Renewal::On => rsx! {
                            Metric { label: preferences.text("hoyolab.renewed_at"), value: compact_datetime(renewed_at.as_deref()).unwrap_or_else(|| preferences.text("hoyolab.renewal_never").to_owned()) }
                        },
                        Renewal::Failed => rsx! {
                            div { class: "metric", dt { {preferences.text("hoyolab.renewed_at")} }
                                dd { StatusMark { status: Status::Failed, text: compact_datetime(rejected_at.as_deref()).unwrap_or_default(), label: preferences.text("hoyolab.renewal_failed").to_owned() } }
                            }
                        },
                        Renewal::Off | Renewal::Unlinked => rsx! {},
                    }
                }
                // Syncing needs a verified link, so the button appears with it.
                if complete || (removable && password_ok) {
                    div { class: "button-row link-actions",
                        if complete {
                            Button { id: "hoyolab-sync", variant: ButtonVariant::Secondary, r#type: "button", disabled, onclick: move |_| {
                                if disabled || !complete || !state.read().password_ok() { return; }
                                spawn_cookie_action(state, "POST", "/me/hoyolab/sync", json!({}), "hoyolab.sync_succeeded", None);
                            }, {preferences.text("hoyolab.sync_uids")} }
                        }
                        if removable && password_ok {
                            Button { id: "hoyolab-remove", variant: ButtonVariant::Destructive, r#type: "button", disabled, onclick: move |_| confirming.set(true), {preferences.text("hoyolab.remove_cookie")} }
                        }
                    }
                }
            }
            RenewalSection { state, renewal, linked_uid, rejected_at, disabled, verify_next, card }
            if folded {
                section { class: paste_class,
                    details { class: "hint-fold paste-fold",
                        summary {
                            Glyph { icon: Icon::Link }
                            span { {preferences.text("hoyolab.paste_fold_on")} }
                            Glyph { icon: Icon::Chevron, class: "chevron" }
                        }
                        {paste_form.clone()}
                    }
                }
            } else {
                section { class: paste_class, "aria-labelledby": "paste-title",
                    h3 { id: "paste-title", class: "icon-title",
                        Glyph { icon: Icon::Link }
                        span { {preferences.text("hoyolab.paste_title")} }
                    }
                    {paste_form}
                }
            }
            if confirming() {
                ModalDialog { id: "remove-cookie-dialog", title: preferences.text("hoyolab.remove_cookie"), onclose: move |_| confirming.set(false),
                    p { {preferences.text(consequences)} }
                    div { class: "actions",
                        Button { variant: ButtonVariant::Destructive, r#type: "button", onclick: move |_| {
                            confirming.set(false);
                            spawn_action(state, move |generation| async move {
                                match crate::api::send("DELETE", "/me/hoyolab/cookie", None).await {
                                    Ok(()) if generation_matches(state, generation) => {
                                        set_status(state, "hoyolab.cookie_removed", "success");
                                        refresh_gate(state, generation).await;
                                    }
                                    Ok(()) => {}
                                    Err(error) => handle_api_error_for(state, generation, error),
                                }
                            });
                        }, {preferences.text("hoyolab.remove_cookie")} }
                        Button { variant: ButtonVariant::Secondary, r#type: "button", onclick: move |_| confirming.set(false), {preferences.text("admin.cancel")} }
                    }
                }
            }
        }
    }
}

/// Required Cookie names absent from pasted text; a `Cookie:` header line is accepted.
/// Cookie names with a non-empty value in a pasted Cookie (or Cookie header line).
fn present_cookies(raw: &str) -> Vec<&str> {
    let raw = raw.trim();
    let raw = raw
        .strip_prefix("Cookie:")
        .or_else(|| raw.strip_prefix("cookie:"))
        .unwrap_or(raw);
    raw.split(';')
        .filter_map(|part| part.split_once('='))
        .filter(|(_, value)| !value.trim().is_empty())
        .map(|(name, _)| name.trim())
        .collect()
}

/// The required names a pasted Cookie lacks; `account_id_v2` too when it carries
/// `cookie_token_v2` (the server refuses the token without its account).
fn missing_cookies(raw: &str) -> Vec<&'static str> {
    let present = present_cookies(raw);
    let mut missing: Vec<&'static str> = REQUIRED_COOKIES
        .into_iter()
        .filter(|name| !present.contains(name))
        .collect();
    if present.contains(&"cookie_token_v2") && !present.contains(&"account_id_v2") {
        missing.push("account_id_v2");
    }
    missing
}

/// Saving this pasted Cookie would drop the redemption credentials the stored one has.
fn drops_redemption(raw: &str, redemption_ready: bool) -> bool {
    redemption_ready && !raw.trim().is_empty() && !present_cookies(raw).contains(&"cookie_token_v2")
}

/// Where the linkage stands, from the user's point of view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinkStep {
    Loading,
    Unavailable,
    NeedsCookie,
    NeedsVerification,
    Unusable,
    Complete,
}

impl LinkStep {
    /// The symbol that leads the notice, so its tone is not carried by colour alone.
    fn icon(self) -> Icon {
        match self {
            Self::Loading => Icon::Loading,
            Self::Unavailable | Self::Unusable => Icon::Failed,
            Self::NeedsCookie => Icon::Info,
            Self::NeedsVerification => Icon::Warning,
            Self::Complete => Icon::Check,
        }
    }

    /// Notice style and message key.
    fn notice(self) -> (&'static str, &'static str) {
        match self {
            Self::Loading => ("", "hoyolab.step_loading"),
            Self::Unavailable => ("error", "hoyolab.step_unavailable"),
            Self::NeedsCookie => ("", "hoyolab.step_needs_cookie"),
            Self::NeedsVerification => ("warn", "hoyolab.step_needs_verification"),
            Self::Unusable => ("error", "hoyolab.step_unusable"),
            Self::Complete => ("success", "hoyolab.step_complete"),
        }
    }
}

/// The status symbol of a stored link state (`HoyolabView.status`, the onboarding
/// `cookie_status` and the admin `link_status`): verified, waiting for the owner,
/// unusable, removed on purpose, or not known.
pub(super) fn link_status(status: Option<&str>) -> Status {
    match status {
        Some("verified") => Status::Done,
        Some("pending_verification" | "not_configured" | "missing") => Status::Open,
        Some("cookie_invalid" | "invalid" | "unreadable" | "storage_unavailable") => Status::Failed,
        Some("removed") => Status::Off,
        _ => Status::Unknown,
    }
}

fn link_step(
    available: Option<bool>,
    stored: bool,
    complete: bool,
    status: Option<&str>,
) -> LinkStep {
    match (available, status) {
        (Some(false), _) => LinkStep::Unavailable,
        _ if complete => LinkStep::Complete,
        (None, None) => LinkStep::Loading,
        (_, Some("cookie_invalid" | "invalid" | "unreadable")) => LinkStep::Unusable,
        (_, Some("storage_unavailable")) => LinkStep::Unavailable,
        // A removed Cookie starts over; saving only stores, verification is a separate step.
        (_, Some("removed")) => LinkStep::NeedsCookie,
        _ if stored => LinkStep::NeedsVerification,
        _ => LinkStep::NeedsCookie,
    }
}

// Linkage mutations can move the onboarding gate either way; refresh it in place
// so the acknowledgement stays visible.
fn spawn_cookie_action(
    state: Signal<AppState>,
    method: &'static str,
    path: &'static str,
    body: Value,
    success: &'static str,
    clear_on_success: Option<Signal<String>>,
) {
    spawn_action(state, move |generation| async move {
        match crate::api::send(method, path, Some(body)).await {
            Ok(()) if generation_matches(state, generation) => {
                if let Some(mut input) = clear_on_success {
                    input.set(String::new());
                }
                set_status(state, success, "success");
                refresh_gate(state, generation).await;
            }
            Ok(()) => {}
            Err(error) => handle_api_error_for(state, generation, error),
        }
    });
}

fn cookie_action_allowed(password_ok: bool, available: Option<bool>) -> bool {
    password_ok && available == Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_actions_require_password_and_known_server_capability() {
        assert!(cookie_action_allowed(true, Some(true)));
        assert!(!cookie_action_allowed(false, Some(true)));
        assert!(!cookie_action_allowed(true, Some(false)));
        assert!(!cookie_action_allowed(true, None));
    }

    #[test]
    fn link_states_map_to_their_status_symbol() {
        assert_eq!(link_status(Some("verified")), Status::Done);
        for waiting in ["pending_verification", "not_configured", "missing"] {
            assert_eq!(link_status(Some(waiting)), Status::Open, "{waiting}");
        }
        for broken in [
            "cookie_invalid",
            "invalid",
            "unreadable",
            "storage_unavailable",
        ] {
            assert_eq!(link_status(Some(broken)), Status::Failed, "{broken}");
        }
        assert_eq!(link_status(Some("removed")), Status::Off);
        // Unknown values and a state that was not fetched never look verified.
        assert_eq!(link_status(Some("synthetic")), Status::Unknown);
        assert_eq!(link_status(None), Status::Unknown);
    }

    #[test]
    fn every_link_step_leads_with_a_symbol_matching_its_tone() {
        use LinkStep::*;
        assert_eq!(Complete.icon(), Icon::Check);
        assert_eq!(NeedsVerification.icon(), Icon::Warning);
        for step in [Unavailable, Unusable] {
            assert_eq!(step.notice().0, "error");
            assert_eq!(step.icon(), Icon::Failed);
        }
        assert_eq!(NeedsCookie.icon(), Icon::Info);
        assert_eq!(Loading.icon(), Icon::Loading);
    }

    #[test]
    fn pasted_cookies_name_each_missing_required_value() {
        assert_eq!(missing_cookies(""), REQUIRED_COOKIES.to_vec());
        assert!(missing_cookies("ltoken_v2=a; ltuid_v2=1; ltmid_v2=m").is_empty());
        assert!(missing_cookies("Cookie: other=x; ltoken_v2=a;ltuid_v2=1; ltmid_v2=m").is_empty());
        assert_eq!(missing_cookies("ltoken_v2=a; ltuid_v2=1"), vec!["ltmid_v2"]);
        // A redemption token without its account is named too (the server refuses it).
        assert_eq!(
            missing_cookies("ltoken_v2=a; ltuid_v2=1; ltmid_v2=m; cookie_token_v2=v2_x"),
            vec!["account_id_v2"]
        );
        assert!(
            missing_cookies(
                "Cookie: ltoken_v2=a; ltuid_v2=1; ltmid_v2=m; cookie_token_v2=v2_x; account_id_v2=1"
            )
            .is_empty()
        );
        // Dropping cookie_token_v2 from a link that redeems is warned about, not refused.
        assert!(drops_redemption(
            "ltoken_v2=a; ltuid_v2=1; ltmid_v2=m",
            true
        ));
        assert!(!drops_redemption(
            "ltoken_v2=a; ltuid_v2=1; ltmid_v2=m",
            false
        ));
        assert!(!drops_redemption(
            "ltoken_v2=a; ltuid_v2=1; ltmid_v2=m; cookie_token_v2=v2_x; account_id_v2=1",
            true
        ));
        assert!(!drops_redemption("  ", true));
        // Old names and empty values do not count.
        assert_eq!(
            missing_cookies("ltoken=a; ltuid=1; ltmid_v2=; ltuid_v2=1"),
            vec!["ltoken_v2", "ltmid_v2"]
        );
    }

    #[test]
    fn saved_but_unverified_cookies_ask_for_verification_next() {
        assert_eq!(
            link_step(Some(true), true, false, Some("removed")),
            LinkStep::NeedsCookie
        );
        use LinkStep::*;
        assert_eq!(link_step(None, false, false, None), Loading);
        assert_eq!(
            link_step(Some(false), true, false, Some("pending_verification")),
            Unavailable
        );
        assert_eq!(
            link_step(Some(true), false, false, Some("storage_unavailable")),
            Unavailable
        );
        assert_eq!(
            link_step(Some(true), false, false, Some("not_configured")),
            NeedsCookie
        );
        assert_eq!(
            link_step(Some(true), true, false, Some("pending_verification")),
            NeedsVerification
        );
        assert_eq!(
            link_step(Some(true), true, false, Some("cookie_invalid")),
            Unusable
        );
        assert_eq!(
            link_step(Some(true), true, false, Some("unreadable")),
            Unusable
        );
        assert_eq!(
            link_step(Some(true), true, true, Some("verified")),
            Complete
        );
        assert_eq!(
            link_step(Some(true), true, false, Some("pending_verification"))
                .notice()
                .0,
            "warn"
        );
    }
}
