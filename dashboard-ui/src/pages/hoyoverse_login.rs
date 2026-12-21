//! The renewal section of Settings › HoYoLAB link (approved mockup, variant A): the
//! automatic-renewal state with its buttons, the HoYoverse login steps inline in the
//! section (never in a dialog: Geetest's popup must stay above the page), and the advanced
//! stoken paste. `app::hoyoverse_login` holds the steps and the requests.
use super::common::{ConfirmDialog, Field, PasswordInput, focus_element};
use super::disclosure::HelpTip;
use super::icons::{Glyph, Icon, Status, StatusMark};
use crate::app::actions::{handle_api_error_for, spawn_action};
use crate::app::captcha::{CaptchaEvent, use_captcha};
use crate::app::data::load_hoyolab;
use crate::app::display::{local_moment, seconds_since, short_time};
use crate::app::hoyoverse_login::{
    Challenge, Flow, Mark, Problem, Step, Stop, captcha_body, clean_code, exchange, resume,
};
use crate::app::preferences::{Preferences, use_preferences};
use crate::app::session::refresh_gate;
use crate::app::state::{AppState, generation_matches, set_status};
use crate::components::{Button, ButtonVariant};
use crate::models::CookieStatus;
use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use serde_json::json;

const HEADING_ID: &str = "renewal-title";

/// Where automatic renewal stands for the link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Renewal {
    /// No verified HoYoLAB account yet: the login links one.
    Unlinked,
    /// Linked without an stoken.
    Off,
    /// An stoken is stored.
    On,
    /// HoYoverse refused the stored stoken.
    Failed,
}

impl Renewal {
    pub(super) fn of(status: Option<&CookieStatus>) -> Self {
        match status {
            Some(status) if status.hoyolab_uid.is_none() => Self::Unlinked,
            Some(status) if status.renewal_rejected => Self::Failed,
            Some(status) if status.renewal_credentials => Self::On,
            Some(_) => Self::Off,
            None => Self::Unlinked,
        }
    }

    /// The value of the "Automatic Cookie renewal" row.
    pub(super) fn mark(self) -> (Status, &'static str) {
        match self {
            Self::Unlinked => (Status::Open, "hoyolab.renewal_needs_link"),
            Self::Off => (Status::Open, "hoyolab.renewal_off"),
            Self::On => (Status::Done, "hoyolab.renewal_on"),
            Self::Failed => (Status::Failed, "hoyolab.renewal_failed"),
        }
    }
}

/// A short local time for a sentence ("09:02", "12/05 09:02").
fn moment_text(value: Option<&str>, ui: Preferences) -> String {
    local_moment(value)
        .map(|moment| short_time(&moment, ui))
        .unwrap_or_default()
}

/// The section. `disabled` follows the Cookie form (password change, server capability);
/// `verify_next` leaves the primary style to the Cookie form's verification.
#[component]
pub(super) fn RenewalSection(
    mut state: Signal<AppState>,
    renewal: Renewal,
    linked_uid: Option<String>,
    rejected_at: Option<String>,
    disabled: bool,
    verify_next: bool,
    /// The section's card class in the settings grid ("panel"), empty in onboarding.
    #[props(default)]
    card: &'static str,
) -> Element {
    let ui = use_preferences();
    let mut flow = use_signal(Flow::default);
    let mut focus_heading = use_signal(|| false);
    // A login asked for on another page (Codes tab, dashboard) starts here; otherwise a
    // login still waiting for the owner is picked up.
    use_effect(move || {
        let requested = state.peek().hoyoverse_login_requested;
        if requested {
            state.write().hoyoverse_login_requested = false;
        }
        if requested && !disabled {
            flow.set(Flow::start());
            focus_heading.set(true);
        } else {
            let generation = state.peek().generation;
            spawn(async move { resume(state, flow, generation).await });
        }
    });
    use_effect(move || {
        if focus_heading() {
            focus_heading.set(false);
            focus_element(HEADING_ID);
        }
    });
    let mut begin = move || {
        flow.set(Flow::start());
        focus_heading.set(true);
    };
    let active = flow.read().active();
    // The login steps take the whole row of the settings grid while they run.
    let wide = if active && !card.is_empty() {
        "wide"
    } else {
        ""
    };
    let class = [card, wide, "renewal-section page-stack"]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    rsx! {
        section { class, "aria-labelledby": HEADING_ID,
            div { class: "card-head",
                h3 { id: HEADING_ID, class: "icon-title", tabindex: "-1",
                    Glyph { icon: Icon::Key }
                    span { {ui.text("hoyolab.renewal_title")} }
                }
                HelpTip { id: "renewal-help", label: ui.text("hoyolab.renewal_title"), {ui.text("hoyolab.renewal_help")} }
            }
            if active {
                LoginFlow { state, flow, linked_uid: linked_uid.clone(), onstep: move |_| focus_heading.set(true) }
            } else {
                RenewalIdle { state, renewal, rejected_at, disabled, verify_next, onlogin: move |_| begin() }
                if renewal != Renewal::Unlinked {
                    AdvancedFold { state, disabled }
                }
            }
        }
    }
}

#[component]
fn RenewalIdle(
    state: Signal<AppState>,
    renewal: Renewal,
    rejected_at: Option<String>,
    disabled: bool,
    verify_next: bool,
    onlogin: EventHandler<()>,
) -> Element {
    let ui = use_preferences();
    let mut confirming = use_signal(|| false);
    let login_variant = if renewal == Renewal::On || verify_next {
        ButtonVariant::Secondary
    } else {
        ButtonVariant::Primary
    };
    let login_key = if renewal == Renewal::On {
        "hoyoverse.relogin"
    } else {
        "hoyoverse.login"
    };
    let failed_note = ui.format(
        "hoyolab.renewal_failed_note",
        &[("at", &moment_text(rejected_at.as_deref(), ui))],
    );
    rsx! {
        match renewal {
            Renewal::Failed => rsx! {
                div { class: "warning with-icon notice error", role: "status", id: "renewal-failed",
                    Glyph { icon: Icon::Failed }
                    div { class: "notice-body", p { "{failed_note}" } }
                }
            },
            // What renewal does sits behind the heading's (?); the status row shows the state.
            Renewal::On | Renewal::Off | Renewal::Unlinked => rsx! {},
        }
        div { class: "button-row",
            Button { id: "hoyoverse-login", variant: login_variant, r#type: "button", disabled, onclick: move |_| if !disabled { onlogin.call(()) },
                Glyph { icon: Icon::Key }
                span { {ui.text(login_key)} }
            }
            if matches!(renewal, Renewal::On | Renewal::Failed) {
                Button { id: "renewal-remove", variant: ButtonVariant::Secondary, r#type: "button", disabled, onclick: move |_| confirming.set(true),
                    Glyph { icon: Icon::Ban }
                    span { {ui.text("hoyolab.renewal_remove")} }
                }
            }
        }
        if confirming() {
            ConfirmDialog { id: "remove-stoken-dialog", title: ui.text("hoyolab.renewal_remove"),
                message: ui.text("hoyolab.renewal_remove_body").to_owned(),
                confirm: ui.text("hoyolab.renewal_remove").to_owned(), danger: true,
                onclose: move |_| confirming.set(false),
                onconfirm: move |_| {
                    confirming.set(false);
                    spawn_action(state, move |generation| async move {
                        match crate::api::send("DELETE", "/me/hoyolab/stoken", None).await {
                            Ok(()) if generation_matches(state, generation) => {
                                set_status(state, "hoyolab.renewal_removed", "success");
                                refresh_gate(state, generation).await;
        load_hoyolab(state).await;
                            }
                            Ok(()) => {}
                            Err(error) => handle_api_error_for(state, generation, error),
                        }
                    });
                },
            }
        }
    }
}

/// The login steps, inline in the section.
#[component]
fn LoginFlow(
    state: Signal<AppState>,
    flow: Signal<Flow>,
    linked_uid: Option<String>,
    onstep: EventHandler<()>,
) -> Element {
    let ui = use_preferences();
    let current = flow.read().clone();
    // Each new step is announced by moving focus back to the section's heading.
    let step_kind = std::mem::discriminant(&current.step);
    let mut seen = use_signal(|| step_kind);
    use_effect(use_reactive!(|step_kind| {
        if *seen.peek() != step_kind {
            seen.set(step_kind);
            onstep.call(());
        }
    }));
    rsx! {
        if let Some(marks) = current.marks() {
            ol { class: "setup-steps login-steps", "aria-label": ui.text("hoyoverse.progress"),
                for (index, (key, mark)) in marks.into_iter().enumerate() {
                    li { key: "{key}", class: "setup-step {mark_class(mark)}", "aria-current": (mark == Mark::Current).then_some("step"),
                        span { class: "step-marker", "aria-hidden": "true",
                            if mark == Mark::Done { Glyph { icon: Icon::Check } } else { "{index + 1}" }
                        }
                        span { class: "step-label", {ui.text(key)} }
                        if mark == Mark::Done { span { class: "visually-hidden", {ui.text("auth.step_done")} } }
                    }
                }
            }
        }
        match current.step.clone() {
            Step::Account => rsx! { AccountStep { state, flow, linked_uid } },
            Step::Captcha(challenge) => rsx! { CaptchaStep { state, flow, challenge } },
            Step::Email { email_hint, resend_available_at } => rsx! { EmailStep { state, flow, email_hint, resend_available_at } },
            Step::Done { newly_linked, uid } => rsx! { DoneStep { flow, newly_linked, uid } },
            Step::Stopped(stop) => rsx! { StoppedStep { flow, stop } },
            Step::Idle => rsx! {},
        }
    }
}

fn mark_class(mark: Mark) -> &'static str {
    match mark {
        Mark::Done => "done",
        Mark::Current => "current",
        Mark::Upcoming => "upcoming",
    }
}

/// The step-wide problem above the step, as symbol plus sentence.
#[component]
fn ProblemNotice(problem: Option<Problem>) -> Element {
    let ui = use_preferences();
    let (tone, icon, text) = match problem {
        Some(Problem::RateLimited(Some(at))) => (
            "error",
            Icon::Hourglass,
            ui.format(
                "hoyoverse.err_rate_limit",
                &[("at", &moment_text(Some(&at), ui))],
            ),
        ),
        Some(Problem::RateLimited(None)) => (
            "error",
            Icon::Hourglass,
            ui.text("hoyoverse.err_rate_limit_later").to_owned(),
        ),
        Some(Problem::Unreachable) => (
            "error",
            Icon::Failed,
            ui.text("hoyoverse.err_unreachable").to_owned(),
        ),
        Some(Problem::Expired) => (
            "warn",
            Icon::Hourglass,
            ui.text("hoyoverse.err_attempt_expired").to_owned(),
        ),
        Some(Problem::CaptchaFailed) => (
            "error",
            Icon::Failed,
            ui.text("hoyoverse.err_captcha_failed").to_owned(),
        ),
        Some(Problem::CaptchaExpired) => (
            "warn",
            Icon::Hourglass,
            ui.text("hoyoverse.err_captcha_expired").to_owned(),
        ),
        Some(Problem::CaptchaLoad) => (
            "error",
            Icon::Failed,
            ui.text("hoyoverse.err_captcha_load").to_owned(),
        ),
        // Field problems sit under their field.
        Some(Problem::Password | Problem::CodeWrong) | None => return rsx! {},
    };
    rsx! {
        div { class: "warning with-icon notice {tone}", role: "alert", id: "login-error",
            Glyph { icon }
            div { class: "notice-body", p { "{text}" } }
        }
    }
}

/// "Contacting HoYoverse…" while a request is on its way.
#[component]
fn Sending(sending: bool) -> Element {
    let ui = use_preferences();
    rsx! {
        if sending {
            p { class: "step-notice login-busy", role: "status",
                Glyph { icon: Icon::Loading, class: "spin" }
                span { {ui.text("hoyoverse.sending")} }
            }
        }
    }
}

/// Login requests run outside the step that sent them (`spawn_forever`): the answer
/// replaces that step, and a task of the replaced step would be cancelled before it
/// finishes. Every answer is still checked against the session generation and the flow's run.
///
/// Ends the login on screen and drops the waiting attempt on the server.
fn cancel_login(mut flow: Signal<Flow>) {
    flow.set(Flow::default());
    spawn_forever(async move { crate::app::hoyoverse_login::cancel().await });
}

#[component]
fn CancelButton(flow: Signal<Flow>) -> Element {
    let ui = use_preferences();
    rsx! {
        Button { id: "login-cancel", variant: ButtonVariant::Secondary, r#type: "button", onclick: move |_| cancel_login(flow),
            {ui.text("admin.cancel")}
        }
    }
}

/// After a stored login: the link and its renewal state are read again.
async fn after_answer(state: Signal<AppState>, flow: Signal<Flow>, generation: u64) {
    let done = flow
        .try_peek()
        .is_ok_and(|flow| matches!(flow.step, Step::Done { .. }));
    if done && generation_matches(state, generation) {
        set_status(state, "hoyoverse.success_title", "success");
        refresh_gate(state, generation).await;
        load_hoyolab(state).await;
    }
}

#[component]
fn AccountStep(state: Signal<AppState>, flow: Signal<Flow>, linked_uid: Option<String>) -> Element {
    let ui = use_preferences();
    let mut account = use_signal(String::new);
    // The password lives here only while typed: it is taken out when sent.
    let mut password = use_signal(String::new);
    let mut email_missing = use_signal(|| false);
    let mut password_missing = use_signal(|| false);
    use_effect(move || {
        if !password.read().is_empty() {
            password_missing.set(false);
        }
    });
    let current = flow.read().clone();
    let password_wrong = current.problem == Some(Problem::Password);
    let password_error = if password_missing() {
        Some("hoyoverse.err_password_required")
    } else if password_wrong {
        Some("hoyoverse.err_password")
    } else {
        None
    };
    let password_invalid = password_error.is_some();
    // Only a linked account can be refused for being another one: then the hint says which.
    let hint = linked_uid
        .as_deref()
        .map(|uid| ui.format("hoyoverse.account_hint", &[("uid", uid)]));
    let account_described = match (hint.is_some(), email_missing()) {
        (true, true) => Some("login-account-hint login-email-error"),
        (true, false) => Some("login-account-hint"),
        (false, true) => Some("login-email-error"),
        (false, false) => None,
    };
    let describedby = if password_invalid {
        "login-privacy login-password-error"
    } else {
        "login-privacy"
    };
    let mut submit = move || {
        if flow.peek().sending || state.peek().busy {
            return;
        }
        let name = account.peek().trim().to_owned();
        if name.is_empty() {
            email_missing.set(true);
            focus_element("login-email");
            return;
        }
        email_missing.set(false);
        if password.peek().is_empty() {
            password_missing.set(true);
            focus_element("login-password");
            return;
        }
        password_missing.set(false);
        let secret = std::mem::take(&mut *password.write());
        let generation = state.peek().generation;
        flow.write().sending = true;
        spawn_forever(async move {
            let body = json!({"account": name, "password": secret});
            exchange(
                state,
                flow,
                generation,
                "POST",
                "/me/hoyolab/login",
                Some(body),
            )
            .await;
            after_answer(state, flow, generation).await;
        });
    };
    rsx! {
        form { class: "form-stack login-form", novalidate: true, onsubmit: move |event| { event.prevent_default(); submit(); },
            ProblemNotice { problem: current.problem.clone() }
            p { id: "login-privacy", class: "privacy-note",
                Glyph { icon: Icon::Shield }
                span { {ui.text("hoyoverse.privacy")} }
            }
            Field { id: "login-email", label: ui.text("hoyoverse.email"),
                input { id: "login-email", r#type: "email", autocomplete: "username", inputmode: "email", spellcheck: "false",
                    "aria-describedby": account_described, "aria-invalid": email_missing().then_some("true"),
                    value: "{account}", oninput: move |event| {
                        account.set(event.value());
                        email_missing.set(false);
                    },
                }
                if let Some(hint) = hint { p { id: "login-account-hint", class: "field-hint", "{hint}" } }
                if email_missing() {
                    p { id: "login-email-error", class: "field-error", role: "alert", {ui.text("hoyoverse.err_email_required")} }
                }
            }
            Field { id: "login-password", label: ui.text("hoyoverse.password"),
                PasswordInput { id: "login-password", value: password, autocomplete: "current-password", describedby: describedby.to_owned(), invalid: password_invalid }
                if let Some(key) = password_error {
                    p { id: "login-password-error", class: "field-error", role: "alert", {ui.text(key)} }
                }
            }
            Sending { sending: current.sending }
            div { class: "button-row",
                Button { id: "login-submit", r#type: "submit", aria_disabled: current.sending.then_some("true"),
                    {ui.text("hoyoverse.submit")}
                }
                CancelButton { flow }
            }
        }
    }
}

#[component]
fn CaptchaStep(
    state: Signal<AppState>,
    flow: Signal<Flow>,
    challenge: Option<Challenge>,
) -> Element {
    let ui = use_preferences();
    let current = flow.read().clone();
    let reload_variant = if current.problem.is_some() || challenge.is_none() {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Secondary
    };
    let reload = move |_| {
        if flow.peek().sending {
            return;
        }
        let generation = state.peek().generation;
        flow.write().sending = true;
        spawn_forever(async move {
            exchange(
                state,
                flow,
                generation,
                "POST",
                "/me/hoyolab/login/captcha/refresh",
                Some(json!({})),
            )
            .await;
        });
    };
    rsx! {
        div { class: "form-stack",
            ProblemNotice { problem: current.problem.clone() }
            p { class: "card-head",
                span { {ui.text("hoyoverse.captcha_body")} }
                HelpTip { id: "captcha-help", label: ui.text("hoyoverse.captcha_title"), {ui.text("hoyoverse.captcha_source")} }
            }
            if let Some(challenge) = challenge {
                CaptchaBox { key: "{current.captcha_round}", state, flow, challenge }
            }
            Sending { sending: current.sending }
            div { class: "button-row",
                Button { id: "captcha-reload", variant: reload_variant, r#type: "button", aria_disabled: current.sending.then_some("true"), onclick: reload,
                    Glyph { icon: Icon::Refresh }
                    span { {ui.text("hoyoverse.captcha_reload")} }
                }
                CancelButton { flow }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum WidgetPhase {
    Loading,
    Shown,
    Closed,
    Broken,
}

/// The box Geetest's widget belongs to; the check itself opens in Geetest's popup above
/// the page.
#[component]
fn CaptchaBox(state: Signal<AppState>, mut flow: Signal<Flow>, challenge: Challenge) -> Element {
    let ui = use_preferences();
    let mut phase = use_signal(|| WidgetPhase::Loading);
    // Whether Geetest's popup is open (the app's Back key closes it first).
    let mut popup = use_signal(|| false);
    let solved_for = challenge.clone();
    let on_event = move |event: CaptchaEvent| match event {
        CaptchaEvent::Ready => {
            phase.set(WidgetPhase::Shown);
            popup.set(true);
        }
        CaptchaEvent::Closed => {
            phase.set(WidgetPhase::Closed);
            popup.set(false);
        }
        CaptchaEvent::Failed => {
            phase.set(WidgetPhase::Broken);
            popup.set(false);
            flow.write().widget_problem(Problem::CaptchaExpired);
        }
        CaptchaEvent::LoadFailed => {
            phase.set(WidgetPhase::Broken);
            popup.set(false);
            flow.write().widget_problem(Problem::CaptchaLoad);
        }
        CaptchaEvent::Solved { result } => {
            popup.set(false);
            if flow.peek().sending {
                return;
            }
            phase.set(WidgetPhase::Closed);
            let body = captcha_body(&solved_for, &result);
            let generation = state.peek().generation;
            flow.write().captcha_sent();
            spawn_forever(async move {
                exchange(
                    state,
                    flow,
                    generation,
                    "POST",
                    "/me/hoyolab/login/captcha",
                    Some(body),
                )
                .await;
                after_answer(state, flow, generation).await;
            });
        }
    };
    let widget = use_captcha(challenge, ui.language_code(), EventHandler::new(on_event));
    #[cfg(feature = "mobile")]
    use_back_closes_popup(popup, widget);
    rsx! {
        div { id: "login-captcha", class: "captcha-box", role: "group", "aria-label": ui.text("hoyoverse.captcha_title"), "data-phase": phase_name(phase()),
            match phase() {
                WidgetPhase::Loading => rsx! {
                    p { class: "state-line", role: "status",
                        Glyph { icon: Icon::Loading, class: "spin" }
                        span { {ui.text("dashboard.loading")} }
                    }
                },
                WidgetPhase::Shown | WidgetPhase::Closed => rsx! {
                    Button { id: "captcha-open", variant: ButtonVariant::Secondary, r#type: "button", onclick: move |_| { widget.open(); popup.set(true); },
                        Glyph { icon: Icon::Shield }
                        span { {ui.text("hoyoverse.captcha_open")} }
                    }
                },
                WidgetPhase::Broken => rsx! {
                    StatusMark { status: Status::Failed, text: ui.text("hoyoverse.captcha_title").to_owned() }
                },
            }
        }
    }
}

/// In the app, Back closes Geetest's popup while it is open (through the popup's own close
/// control) instead of sending the app to the background: the popup is not an app dialog,
/// so it registers with the Back stack itself.
#[cfg(feature = "mobile")]
fn use_back_closes_popup(mut popup: Signal<bool>, widget: crate::app::captcha::CaptchaHandle) {
    use std::{cell::Cell, rc::Rc};
    let entry = use_hook(|| Rc::new(Cell::new(None::<u64>)));
    let registered = Rc::clone(&entry);
    use_effect(move || match (popup(), registered.get()) {
        (true, None) => registered.set(Some(crate::mobile::back::register(
            true,
            EventHandler::new(move |_| {
                widget.close();
                // Also when the popup gave no close event: the next Back leaves as usual.
                popup.set(false);
            }),
        ))),
        (false, Some(key)) => {
            crate::mobile::back::unregister(key);
            registered.set(None);
        }
        _ => {}
    });
    use_drop(move || {
        if let Some(key) = entry.take() {
            crate::mobile::back::unregister(key);
        }
    });
}

fn phase_name(phase: WidgetPhase) -> &'static str {
    match phase {
        WidgetPhase::Loading => "loading",
        WidgetPhase::Shown => "shown",
        WidgetPhase::Closed => "closed",
        WidgetPhase::Broken => "broken",
    }
}

#[component]
fn EmailStep(
    state: Signal<AppState>,
    flow: Signal<Flow>,
    email_hint: Option<String>,
    resend_available_at: Option<String>,
) -> Element {
    let ui = use_preferences();
    super::dashboard::use_clock_provider();
    let clock = super::dashboard::use_clock();
    let _ = clock();
    let mut code = use_signal(String::new);
    let mut code_missing = use_signal(|| false);
    let current = flow.read().clone();
    let wrong = current.problem == Some(Problem::CodeWrong);
    let code_error = if code_missing() {
        Some("hoyoverse.err_code_required")
    } else if wrong {
        Some("hoyoverse.err_code_wrong")
    } else {
        None
    };
    let code_invalid = code_error.is_some();
    let wait = seconds_since(resend_available_at.as_deref())
        .filter(|elapsed| *elapsed < 0)
        .map(|elapsed| -elapsed);
    let body_text = ui.format(
        "hoyoverse.email_body",
        &[("email", email_hint.as_deref().unwrap_or_default())],
    );
    let describedby = if code_invalid {
        "login-code-hint login-code-error"
    } else {
        "login-code-hint"
    };
    let mut submit = move || {
        if flow.peek().sending {
            return;
        }
        let Some(value) = clean_code(&code.peek()) else {
            code_missing.set(true);
            focus_element("login-code");
            return;
        };
        code_missing.set(false);
        let generation = state.peek().generation;
        flow.write().sending = true;
        spawn_forever(async move {
            exchange(
                state,
                flow,
                generation,
                "POST",
                "/me/hoyolab/login/code",
                Some(json!({"code": value})),
            )
            .await;
            after_answer(state, flow, generation).await;
        });
    };
    let resend = move |_| {
        if flow.peek().sending {
            return;
        }
        let generation = state.peek().generation;
        flow.write().sending = true;
        spawn_forever(async move {
            exchange(
                state,
                flow,
                generation,
                "POST",
                "/me/hoyolab/login/email",
                Some(json!({})),
            )
            .await;
        });
    };
    rsx! {
        form { class: "form-stack", novalidate: true, onsubmit: move |event| { event.prevent_default(); submit(); },
            ProblemNotice { problem: current.problem.clone() }
            p { id: "login-code-hint", "{body_text}" }
            Field { id: "login-code", label: ui.text("hoyoverse.code"),
                input { id: "login-code", class: "code-input", r#type: "text", inputmode: "numeric", autocomplete: "one-time-code",
                    maxlength: "16", spellcheck: "false", "aria-describedby": describedby, "aria-invalid": code_invalid.then_some("true"),
                    value: "{code}", oninput: move |event| {
                        code.set(event.value());
                        code_missing.set(false);
                    },
                }
                if let Some(key) = code_error {
                    p { id: "login-code-error", class: "field-error", role: "alert", {ui.text(key)} }
                }
            }
            Sending { sending: current.sending }
            div { class: "button-row",
                Button { id: "login-code-submit", r#type: "submit", aria_disabled: current.sending.then_some("true"),
                    {ui.text("hoyoverse.code_submit")}
                }
                if let Some(seconds) = wait {
                    Button { id: "login-resend", variant: ButtonVariant::Secondary, r#type: "button", disabled: true,
                        {ui.format("hoyoverse.resend_wait", &[("n", &seconds.to_string())])}
                    }
                } else {
                    Button { id: "login-resend", variant: ButtonVariant::Secondary, r#type: "button", aria_disabled: current.sending.then_some("true"), onclick: resend,
                        Glyph { icon: Icon::Refresh }
                        span { {ui.text("hoyoverse.resend")} }
                    }
                }
                CancelButton { flow }
            }
        }
    }
}

#[component]
fn DoneStep(flow: Signal<Flow>, newly_linked: bool, uid: String) -> Element {
    let ui = use_preferences();
    let (status, key) = Renewal::On.mark();
    rsx! {
        div { class: "form-stack",
            div { class: "with-icon notice success", role: "status", id: "login-done",
                Glyph { icon: Icon::Check }
                div { class: "notice-body",
                    strong { {ui.text("hoyoverse.success_title")} }
                    p { {ui.text(if newly_linked { "hoyoverse.success_linked" } else { "hoyoverse.success_body" })} }
                }
            }
            dl { class: "metric-list",
                div { class: "metric", dt { {ui.text("hoyolab.hoyolab_uid")} } dd { "{uid}" } }
                div { class: "metric", dt { {ui.text("hoyolab.renewal_status")} } dd { StatusMark { status, text: ui.text(key).to_owned() } } }
            }
            div { class: "button-row",
                Button { id: "login-close", r#type: "button", onclick: move |_| { let mut flow = flow; flow.set(Flow::default()); },
                    {ui.text("admin.close")}
                }
            }
        }
    }
}

#[component]
fn StoppedStep(flow: Signal<Flow>, stop: Stop) -> Element {
    let ui = use_preferences();
    let (title, text) = match &stop {
        Stop::Mismatch { got, linked } => (
            Some(ui.text("hoyoverse.err_mismatch_title")),
            ui.format("hoyoverse.err_mismatch", &[("got", got), ("uid", linked)]),
        ),
        Stop::Unknown => (None, ui.text("hoyoverse.err_unknown").to_owned()),
    };
    rsx! {
        div { class: "form-stack",
            div { class: "warning with-icon notice error", role: "alert", id: "login-error",
                Glyph { icon: Icon::Failed }
                div { class: "notice-body",
                    if let Some(title) = title { strong { "{title}" } }
                    p { "{text}" }
                }
            }
            div { class: "button-row",
                Button { id: "login-start-over", r#type: "button", onclick: move |_| { let mut flow = flow; flow.set(Flow::start()); },
                    {ui.text("hoyoverse.start_over")}
                }
                Button { id: "login-close", variant: ButtonVariant::Secondary, r#type: "button", onclick: move |_| { let mut flow = flow; flow.set(Flow::default()); },
                    {ui.text("admin.close")}
                }
            }
        }
    }
}

/// An stoken (v2) as pasted: it must start with `v2_` (the server checks the rest).
fn stoken_format_ok(raw: &str) -> bool {
    raw.trim().starts_with("v2_")
}

/// The advanced paste of an stoken obtained elsewhere; saving never contacts HoYoverse.
#[component]
fn AdvancedFold(state: Signal<AppState>, disabled: bool) -> Element {
    let ui = use_preferences();
    let stoken = use_signal(String::new);
    let mut mid = use_signal(String::new);
    let mut checked = use_signal(|| false);
    let mut mid_refused = use_signal(|| false);
    let format_wrong = checked() && !stoken_format_ok(&stoken());
    let stoken_described = if format_wrong {
        "stoken-hint stoken-format"
    } else {
        "stoken-hint"
    };
    let mid_described = mid_refused().then_some("stoken-mid-error");
    let mut save = move || {
        checked.set(true);
        if disabled || state.peek().busy || !stoken_format_ok(&stoken.peek()) {
            focus_element("stoken-value");
            return;
        }
        if mid.peek().trim().is_empty() {
            focus_element("stoken-mid");
            return;
        }
        mid_refused.set(false);
        let body = json!({"stoken": stoken.peek().trim(), "mid": mid.peek().trim()});
        spawn_action(state, move |generation| async move {
            match crate::api::send("PUT", "/me/hoyolab/stoken", Some(body)).await {
                Ok(()) if generation_matches(state, generation) => {
                    let mut stoken = stoken;
                    if let Ok(mut value) = stoken.try_write() {
                        value.clear();
                    }
                    if let Ok(mut value) = mid.try_write() {
                        value.clear();
                    }
                    if let Ok(mut value) = checked.try_write() {
                        *value = false;
                    }
                    set_status(state, "hoyolab.stoken_saved", "success");
                    refresh_gate(state, generation).await;
                    load_hoyolab(state).await;
                }
                Ok(()) => {}
                Err(error) if error.is_conflict() => {
                    if let Ok(mut value) = mid_refused.try_write() {
                        *value = true;
                    }
                }
                Err(error) => handle_api_error_for(state, generation, error),
            }
        });
    };
    rsx! {
        details { class: "hint-fold advanced-fold",
            summary {
                Glyph { icon: Icon::Key }
                span { {ui.text("hoyolab.advanced_title")} }
                Glyph { icon: Icon::Chevron, class: "chevron" }
            }
            form { class: "form-stack", novalidate: true, onsubmit: move |event| { event.prevent_default(); save(); },
                p { id: "stoken-hint", class: "field-hint", {ui.text("hoyolab.advanced_hint")} }
                Field { id: "stoken-value", label: ui.text("hoyolab.stoken"),
                    PasswordInput { id: "stoken-value", value: stoken, autocomplete: "off", describedby: stoken_described.to_owned(), invalid: format_wrong }
                    if format_wrong { p { id: "stoken-format", class: "field-error", {ui.text("hoyolab.stoken_format")} } }
                }
                Field { id: "stoken-mid", label: ui.text("hoyolab.mid"),
                    input { id: "stoken-mid", r#type: "text", autocomplete: "off", spellcheck: "false",
                        "aria-describedby": mid_described, "aria-invalid": mid_refused().then_some("true"),
                        value: "{mid}", oninput: move |event| { mid.set(event.value()); mid_refused.set(false); },
                    }
                    if mid_refused() {
                        p { id: "stoken-mid-error", class: "field-error", role: "alert", {ui.text("hoyolab.mid_mismatch")} }
                    }
                }
                div { class: "button-row",
                    Button { id: "stoken-save", variant: ButtonVariant::Secondary, r#type: "submit", disabled: disabled || stoken().trim().is_empty(),
                        {ui.text("hoyolab.stoken_save")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(uid: Option<&str>, credentials: bool, rejected: bool) -> CookieStatus {
        serde_json::from_value(json!({
            "id": null, "hoyolab_uid": uid, "status": "verified", "setup_complete": uid.is_some(),
            "updated_at": null, "verification_available": true,
            "renewal_credentials": credentials, "renewal_rejected": rejected
        }))
        .unwrap()
    }

    #[test]
    fn renewal_follows_the_link_and_its_stoken() {
        assert_eq!(Renewal::of(None), Renewal::Unlinked);
        assert_eq!(
            Renewal::of(Some(&status(None, false, false))),
            Renewal::Unlinked
        );
        assert_eq!(
            Renewal::of(Some(&status(Some("1"), false, false))),
            Renewal::Off
        );
        assert_eq!(
            Renewal::of(Some(&status(Some("1"), true, false))),
            Renewal::On
        );
        assert_eq!(
            Renewal::of(Some(&status(Some("1"), false, true))),
            Renewal::Failed
        );
        // Older servers send neither field: a linked account reads as "not set up".
        let old: CookieStatus = serde_json::from_value(json!({
            "id": null, "hoyolab_uid": "1", "status": "verified", "setup_complete": true,
            "updated_at": null, "verification_available": true
        }))
        .unwrap();
        assert_eq!(Renewal::of(Some(&old)), Renewal::Off);
        assert_eq!(
            Renewal::Failed.mark(),
            (Status::Failed, "hoyolab.renewal_failed")
        );
        assert_eq!(Renewal::On.mark().0, Status::Done);
    }

    #[test]
    fn a_pasted_stoken_must_be_the_v2_form() {
        assert!(stoken_format_ok(" v2_synthetic "));
        assert!(!stoken_format_ok("synthetic-v1"));
        assert!(!stoken_format_ok(""));
    }
}
