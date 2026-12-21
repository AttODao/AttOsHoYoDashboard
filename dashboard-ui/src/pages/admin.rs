use super::admin_codes::AdminCodesCard;
use super::common::{
    ConfirmDialog, Field, LoadError, ModalDialog, PasswordInput, Skeleton, game_name,
};
use super::disclosure::Fold;
use super::hoyolab::link_status;
use super::icons::{Glyph, Icon, Status, StatusMark};
use super::notifications::AdminChannelCard;
use super::rewards::{reward_label, run_status, run_tone};
use crate::app::actions::spawn_action;
use crate::app::credentials::{self, CopyState, CredentialResult};
use crate::app::data::{load_admin_audit, load_admin_users};
use crate::app::display::{datetime_text, error_text};
use crate::app::preferences::use_preferences;
use crate::app::session::{refresh_me, signed_out};
use crate::app::state::{AppState, Page, Phase, generation_matches, set_page, set_status};
use crate::components::{Button, ButtonVariant, Card, CardContent, CardHeader, CardTitle};
use crate::models::{AdminGameHealth, AuditEntry, UserView};
use dioxus::prelude::*;
use serde_json::json;

fn is_admin(state: Signal<AppState>) -> bool {
    let read = state.read();
    read.phase == Phase::SignedIn
        && read.password_ok()
        && read.me.as_ref().is_some_and(|me| me.active && me.is_admin)
}

fn current_admin(state: Signal<AppState>, generation: u64) -> bool {
    generation_matches(state, generation) && is_admin(state)
}

fn protected_last_admin(user: &UserView, users: &[UserView]) -> bool {
    user.active
        && user.is_admin
        && users
            .iter()
            .filter(|user| user.active && user.is_admin)
            .count()
            <= 1
}

fn is_own_user(state: Signal<AppState>, target: uuid::Uuid) -> bool {
    state.read().me.as_ref().is_some_and(|me| me.id == target)
}

// UI feedback only; the backend remains the authority on lifecycle policy.
fn guard_user_change(state: Signal<AppState>, target: uuid::Uuid) -> bool {
    if !is_admin(state) || state.read().busy {
        return false;
    }
    let last_admin = {
        let read = state.read();
        let users = read.admin_users.as_deref().unwrap_or_default();
        let Some(user) = users.iter().find(|user| user.id == target) else {
            return false;
        };
        protected_last_admin(user, users)
    };
    if last_admin {
        set_status(
            state,
            "admin.the_last_active_administrator_cannot_be_disabled_or_deleted",
            "error",
        );
        return false;
    }
    !is_own_user(state, target)
}

#[component]
pub(super) fn AdminPage(state: Signal<AppState>) -> Element {
    let prefs = use_preferences();
    rsx! { div { class: "page-stack", h1 { {prefs.text("admin.admin_settings")} } AdminCard { state } } }
}

#[component]
fn AdminCard(state: Signal<AppState>) -> Element {
    let prefs = use_preferences();
    let mut username = use_signal(String::new);
    let mut result = use_signal(|| None::<CredentialResult>);
    let mut search = use_signal(String::new);
    let mut attention_only = use_signal(|| false);
    let generation = state.read().generation;
    use_effect(move || {
        let generation = state.read().generation;
        if let Ok(mut value) = result.try_write() {
            credentials::clear_stale(&mut value, generation);
        }
    });
    // The existing owner-key boundary unmounts this signal on account changes.
    if !is_admin(state) {
        return rsx! { p { role: "alert", {prefs.text("admin.administrator_access_required")} } };
    }
    let users = state.read().admin_users.clone().unwrap_or_default();
    let shown = visible_users(&users, &search(), attention_only());
    let attention = users.iter().filter(|user| needs_attention(user)).count();
    // The rule shows only as the error once the typed name breaks it.
    let username_error = !username.read().is_empty() && !username_ok(&username.read());
    let mut create = move |_: ()| {
        if !is_admin(state) || state.read().busy || !username_ok(&username.read()) {
            return;
        }
        result.set(None);
        let user = username.read().clone();
        spawn_action(state, move |generation| async move {
            if !current_admin(state, generation) {
                return;
            }
            let Ok(secret) = credentials::generate() else {
                set_status(
                    state,
                    "admin.could_not_generate_a_secure_password_try_again",
                    "error",
                );
                return;
            };
            let outcome = credentials::create(&user, &secret)
                .await
                .map(|user| user.username);
            match CredentialResult::after_success(outcome, secret, generation) {
                Ok(value) if current_admin(state, generation) => {
                    if let Ok(mut result) = result.try_write() {
                        *result = Some(value);
                    }
                    if let Ok(mut username) = username.try_write() {
                        username.clear();
                    }
                    load_admin_users(state).await;
                    load_admin_audit(state, false).await;
                }
                Ok(_) => {}
                Err(error) => admin_error(
                    state,
                    generation,
                    error,
                    "admin.could_not_create_user",
                    "admin.please_sign_in_again",
                ),
            }
        });
    };
    rsx! {
        // Users and the audit log across the row (folded); the short cards side by side below.
        div { class: "settings-grid three",
            Card { class: "wide",
                CardHeader { CardTitle { {prefs.text("admin.manage_users")} } }
                CardContent { class: "form-stack",
                    if state.read().admin_error.is_some() { LoadError { state, message: prefs.text("admin.could_not_load_users") } }
                    else if state.read().admin_users.is_none() { Skeleton { label: prefs.text("admin.loading_users") } }
                    else if users.is_empty() { p { {prefs.text("admin.no_users")} } }
                    else {
                        Fold { section: "admin/users", title: prefs.text("settings.list").to_owned(), count: users.len(),
                            aside: (attention > 0).then(|| format!("{} {attention}", prefs.text("admin.needs_attention"))),
                        div { class: "admin-filters",
                            div { class: "admin-search",
                                label { r#for: "admin-search", {prefs.text("admin.search_users")} }
                                input { id: "admin-search", r#type: "search", autocomplete: "off", value: "{search}", oninput: move |event| search.set(event.value()) }
                            }
                            label { class: "checkbox-row", r#for: "admin-attention-only",
                                input { id: "admin-attention-only", r#type: "checkbox", checked: attention_only(), onchange: move |event| attention_only.set(event.checked()) }
                                span { {prefs.format("admin.needs_attention_only", &[("count", &attention.to_string())])} }
                            }
                        }
                        if shown.is_empty() { p { role: "status", {prefs.text("admin.no_matching_users")} } }
                        else {
                            div { class: "table-wrap admin-users", role: "region", tabindex: "0", "aria-label": prefs.text("admin.manage_users"),
                                table { "aria-label": prefs.text("admin.manage_users"),
                                    thead { tr {
                                        th { scope: "col", {prefs.text("admin.username")} }
                                        th { scope: "col", {prefs.text("admin.status")} }
                                        th { scope: "col", {prefs.text("admin.hoyolab")} }
                                        th { scope: "col", {prefs.text("admin.last_login")} }
                                        th { scope: "col", {prefs.text("admin.actions")} }
                                    } }
                                    tbody {
                                        for user in shown { AdminUserRow { key: "{user.id}", state, user, result } }
                                    }
                                }
                            }
                        }
                        }
                    }
                }
            }
            AuditCard { state }
            Card {
                CardHeader { CardTitle { {prefs.text("admin.create_user")} } }
                CardContent {
                    form { class: "form-stack", onsubmit: move |event| { event.prevent_default(); create(()); },
                        Field { id: "admin-create-username", label: prefs.text("admin.username"),
                            input { id: "admin-create-username", autocomplete: "off", maxlength: "64",
                                "aria-describedby": username_error.then_some("admin-create-username-error"),
                                "aria-invalid": if username_error { "true" } else { "false" },
                                value: "{username}", oninput: move |event| username.set(event.value()) }
                            if username_error { p { id: "admin-create-username-error", class: "field-error", {prefs.text("admin.username_rules")} } }
                        }
                        Button { r#type: "submit", disabled: username.read().is_empty() || username_error, {prefs.text("admin.create_user_2")} }
                    }
                }
            }
            AdminCodesCard { state }
            AdminChannelCard { state }
            if result.read().as_ref().is_some_and(|value| value.generation == generation) {
                CredentialDialog { state, result }
            }
        }
    }
}

/// Account lifecycle history, newest first, with older pages on request.
#[component]
fn AuditCard(state: Signal<AppState>) -> Element {
    let prefs = use_preferences();
    let rows = state.read().admin_audit.clone();
    let more = state.read().admin_audit_more;
    let loaded = rows.as_ref().map_or(0, Vec::len);
    rsx! {
        Card { class: "wide",
            CardHeader { CardTitle { {prefs.text("admin.audit_log")} } }
            CardContent { class: "form-stack",
                if let Some(error) = state.read().admin_audit_error.clone() { LoadError { state, message: prefs.text(&error) } }
                if let Some(rows) = rows {
                    if rows.is_empty() { p { {prefs.text("admin.no_audit_entries")} } }
                    else {
                        // The loaded entries; with older ones still on the server the count says "+".
                        Fold { section: "admin/audit", title: prefs.text("settings.list").to_owned(),
                            count: (!more).then_some(loaded), aside: more.then(|| format!("{loaded}+")),
                        div { class: "table-wrap", role: "region", tabindex: "0", "aria-label": prefs.text("admin.audit_log"),
                            table { class: "audit-log",
                                thead { tr {
                                    th { scope: "col", {prefs.text("admin.audit_time")} }
                                    th { scope: "col", {prefs.text("admin.audit_action")} }
                                    th { scope: "col", {prefs.text("admin.audit_actor")} }
                                    th { scope: "col", {prefs.text("admin.audit_target")} }
                                } }
                                tbody {
                                    for entry in rows { AuditRow { key: "{entry.id}", entry } }
                                }
                            }
                        }
                        if more {
                            Button { variant: ButtonVariant::Secondary, r#type: "button", onclick: move |_| {
                                spawn_action(state, move |_| async move { load_admin_audit(state, true).await; });
                            }, {prefs.text("admin.load_older")} }
                        }
                        }
                    }
                } else if state.read().admin_audit_error.is_none() {
                    Skeleton { label: prefs.text("admin.loading_audit") }
                }
            }
        }
    }
}

#[component]
fn AuditRow(entry: AuditEntry) -> Element {
    let prefs = use_preferences();
    let deleted = prefs.text("admin.deleted_user");
    rsx! {
        tr {
            td { time { datetime: "{entry.created_at}", {datetime_text(Some(&entry.created_at), prefs)} } }
            td { {audit_action(&entry.action, prefs)} }
            td { {entry.actor.clone().unwrap_or_else(|| prefs.text("admin.system").to_owned())} }
            td { {entry.target.clone().unwrap_or_else(|| deleted.to_owned())} }
        }
    }
}

fn audit_action(action: &str, prefs: crate::app::preferences::Preferences) -> &'static str {
    prefs.text(match action {
        "bootstrap_admin" => "audit.bootstrap_admin",
        "signed_in" => "audit.signed_in",
        "sign_in_failed" => "audit.sign_in_failed",
        "password_changed" => "audit.password_changed",
        "password_reset" => "audit.password_reset",
        "api_token_created" => "audit.api_token_created",
        "api_token_revoked" => "audit.api_token_revoked",
        "user_created" => "audit.user_created",
        "user_enabled" => "audit.user_enabled",
        "user_disabled" => "audit.user_disabled",
        "admin_granted" => "audit.admin_granted",
        "admin_revoked" => "audit.admin_revoked",
        "user_deletion_requested" => "audit.user_deletion_requested",
        "hoyolab_cookie_submitted" => "audit.hoyolab_cookie_submitted",
        "hoyolab_cookie_verified" => "audit.hoyolab_cookie_verified",
        "hoyolab_cookie_removed" => "audit.hoyolab_cookie_removed",
        "passkey_registered" => "audit.passkey_registered",
        "passkey_deleted" => "audit.passkey_deleted",
        "reward_delete_checked" => "audit.reward_delete_checked",
        _ => "audit.other",
    })
}

fn admin_error(
    state: Signal<AppState>,
    generation: u64,
    error: crate::api::ApiError,
    message: &'static str,
    sign_in: &'static str,
) {
    if !current_admin(state, generation) {
        return;
    }
    if error.is_unauthorized() {
        signed_out(state, sign_in);
    } else {
        set_status(state, message, "error");
    }
}

/// A pending row action awaiting confirmation.
#[derive(Clone, Copy, PartialEq)]
enum RowAction {
    Reissue,
    Activation,
    Role,
}

#[component]
fn AdminUserRow(
    state: Signal<AppState>,
    user: UserView,
    result: Signal<Option<CredentialResult>>,
) -> Element {
    let prefs = use_preferences();
    let mut deleting = use_signal(|| false);
    let mut confirming = use_signal(|| None::<RowAction>);
    let last_admin = protected_last_admin(
        &user,
        state.read().admin_users.as_deref().unwrap_or_default(),
    );
    let own_account = is_own_user(state, user.id);
    let link = link_label(user.link_status.as_deref(), prefs);
    let claims = user.automatic_claims.unwrap_or_default();
    let username = user.username.clone();
    let reissue = {
        let user = user.clone();
        move || {
            if !is_admin(state) || state.read().busy {
                return;
            }
            let id = user.id;
            let name = user.username.clone();
            let mut result = result;
            result.set(None);
            spawn_action(state, move |generation| async move {
                if !current_admin(state, generation) {
                    return;
                }
                let Ok(secret) = credentials::generate() else {
                    set_status(
                        state,
                        "admin.could_not_generate_a_secure_password_try_again",
                        "error",
                    );
                    return;
                };
                let outcome = crate::api::send(
                    "PUT",
                    &format!("/admin/users/{id}/temporary-password"),
                    Some(json!({"temporary_password": &secret})),
                )
                .await
                .map(|()| name);
                match CredentialResult::after_success(outcome, secret, generation) {
                    Ok(value) if current_admin(state, generation) => {
                        if let Ok(mut result) = result.try_write() {
                            *result = Some(value);
                        }
                        if refresh_me(state).await && current_admin(state, generation) {
                            load_admin_users(state).await;
                            load_admin_audit(state, false).await;
                        }
                    }
                    Ok(_) => {}
                    Err(error) => admin_error(
                        state,
                        generation,
                        error,
                        "admin.could_not_reissue_password",
                        "admin.please_sign_in_again",
                    ),
                }
            });
        }
    };
    let patch = {
        let user = user.clone();
        move |body: serde_json::Value, success: &'static str| {
            if !guard_user_change(state, user.id) {
                return;
            }
            let id = user.id;
            spawn_action(state, move |generation| async move {
                if !current_admin(state, generation) {
                    return;
                }
                match crate::api::send("PATCH", &format!("/admin/users/{id}"), Some(body)).await {
                    Ok(()) if current_admin(state, generation) => {
                        set_status(state, success, "success");
                        if refresh_me(state).await && current_admin(state, generation) {
                            load_admin_users(state).await;
                            load_admin_audit(state, false).await;
                        }
                    }
                    Ok(()) => {}
                    Err(error) => admin_error(
                        state,
                        generation,
                        error,
                        "admin.could_not_update_user",
                        "admin.please_sign_in_again",
                    ),
                }
            });
        }
    };
    let confirm = confirming();
    rsx! {
        tr {
            th { scope: "row",
                "{user.username}"
                if user.is_admin { " " span { class: "role-chip", Glyph { icon: Icon::Shield, class: "icon-sm" } {prefs.text("admin.admin")} } }
                if user.must_change_password { span { class: "role-chip", Glyph { icon: Icon::Key, class: "icon-sm" } {prefs.text("admin.awaiting_password_change")} } }
            }
            td {
                StatusMark {
                    class: "badge",
                    status: if user.active { Status::Done } else { Status::Off },
                    text: prefs.text(if user.active { "admin.active" } else { "admin.inactive" }).to_owned(),
                }
            }
            td { class: "admin-link",
                StatusMark { status: link_status(user.link_status.as_deref()), text: link.to_owned() }
                if needs_attention(&user) { " " StatusMark { class: "badge", status: Status::Warn, text: prefs.text("admin.needs_attention").to_owned() } }
                if claims > 0 { span { class: "role-chip", Glyph { icon: Icon::Gift, class: "icon-sm" } {prefs.format("admin.automatic_claims", &[("count", &claims.to_string())])} } }
                if let Some(health) = user.hoyolab.as_ref().filter(|_| linked(&user)) {
                    p { class: "run-reason",
                        Glyph { icon: Icon::Clock, class: "icon-sm" } " "
                        if let Some(at) = health.status_fetched_at.as_deref() {
                            {prefs.text("admin.status_fetched")} " "
                            time { datetime: "{at}", {datetime_text(Some(at), prefs)} }
                        } else {
                            {prefs.text("admin.status_not_fetched")}
                        }
                    }
                    for game in health.games.iter().cloned() { GameHealthLine { key: "{game.game_kind}", game } }
                }
            }
            td { {user.last_login_at.as_deref().map_or_else(|| prefs.text("admin.never_signed_in").to_owned(), |at| datetime_text(Some(at), prefs))} }
            td {
                div { class: "actions admin-user-actions",
                RowActionButton { icon: Icon::Key, variant: ButtonVariant::Secondary, disabled: result.read().is_some(),
                    name: if own_account { prefs.text("admin.change_password") } else { prefs.text("admin.reissue_password") },
                    onclick: move |_| {
                        if !is_admin(state) || state.read().busy { return; }
                        // Self-reissue revokes the session before its generated secret can be delivered.
                        if is_own_user(state, user.id) { set_page(state, Page::Security); return; }
                        confirming.set(Some(RowAction::Reissue));
                    }
                }
                RowActionButton { icon: if user.active { Icon::Ban } else { Icon::Check }, variant: ButtonVariant::Secondary, disabled: own_account && !last_admin,
                    name: if user.active { prefs.text("admin.disable") } else { prefs.text("admin.re_enable") },
                    onclick: move |_| {
                        if guard_user_change(state, user.id) { confirming.set(Some(RowAction::Activation)); }
                    }
                }
                RowActionButton { icon: if user.is_admin { Icon::ShieldOff } else { Icon::Shield }, variant: ButtonVariant::Secondary, disabled: own_account,
                    name: if user.is_admin { prefs.text("admin.revoke_admin") } else { prefs.text("admin.grant_admin") },
                    onclick: move |_| {
                        if guard_user_change(state, user.id) { confirming.set(Some(RowAction::Role)); }
                    }
                }
                RowActionButton { icon: Icon::Trash, variant: ButtonVariant::Destructive, disabled: own_account && !last_admin,
                    name: prefs.text("deletion.delete_user"),
                    onclick: move |_| {
                        if guard_user_change(state, user.id) { deleting.set(true); }
                    }
                }
                }
                if deleting() { DeleteUserDialog { state, user: user.clone(), deleting } }
                if let Some(action) = confirm {
                    ConfirmDialog {
                        id: format!("admin-confirm-{}", user.id),
                        title: match action {
                            RowAction::Reissue => prefs.text("admin.reissue_password"),
                            RowAction::Activation if user.active => prefs.text("admin.disable"),
                            RowAction::Activation => prefs.text("admin.re_enable"),
                            RowAction::Role if user.is_admin => prefs.text("admin.revoke_admin"),
                            RowAction::Role => prefs.text("admin.grant_admin"),
                        },
                        message: prefs.format(match action {
                            RowAction::Reissue => "admin.confirm_reissue",
                            RowAction::Activation if user.active => "admin.confirm_disable",
                            RowAction::Activation => "admin.confirm_reenable",
                            RowAction::Role if user.is_admin => "admin.confirm_revoke_admin",
                            RowAction::Role => "admin.confirm_grant_admin",
                        }, &[("username", &username)]),
                        confirm: match action {
                            RowAction::Reissue => prefs.text("admin.reissue_password"),
                            RowAction::Activation if user.active => prefs.text("admin.disable"),
                            RowAction::Activation => prefs.text("admin.re_enable"),
                            RowAction::Role if user.is_admin => prefs.text("admin.revoke_admin"),
                            RowAction::Role => prefs.text("admin.grant_admin"),
                        }.to_owned(),
                        danger: action != RowAction::Role || user.is_admin,
                        onclose: move |_| confirming.set(None),
                        onconfirm: {
                            let reissue = reissue.clone();
                            let active = user.active;
                            let is_admin_now = user.is_admin;
                            move |_| {
                                confirming.set(None);
                                match action {
                                    RowAction::Reissue => reissue(),
                                    // Re-enabling turns automatic claiming off server-side; say so.
                                    RowAction::Activation => patch(json!({"active": !active}), if active { "admin.user_updated" } else { "admin.user_reenabled_automatic_claiming_off" }),
                                    RowAction::Role => patch(json!({"is_admin": !is_admin_now}), "admin.user_updated"),
                                }
                            }
                        },
                    }
                }
            }
        }
    }
}

/// One per-user action as an icon button. `name` is its accessible name and the tooltip,
/// which shows on hover and on keyboard focus (unavailable actions use `aria-disabled` so
/// keyboard and touch users can still focus them and read their name). The confirmation
/// dialog repeats the name before anything runs.
#[component]
fn RowActionButton(
    icon: Icon,
    name: &'static str,
    variant: ButtonVariant,
    disabled: bool,
    onclick: EventHandler<MouseEvent>,
) -> Element {
    let mut dismissed = use_signal(|| false);
    rsx! {
        span {
            class: "icon-action",
            "data-dismissed": dismissed().then_some("true"),
            onmouseenter: move |_| dismissed.set(false),
            onfocusin: move |_| dismissed.set(false),
            onkeydown: move |event: KeyboardEvent| {
                if event.key() == Key::Escape && !dismissed() {
                    event.stop_propagation();
                    dismissed.set(true);
                }
            },
            Button {
                variant,
                r#type: "button",
                "aria-disabled": disabled.then_some("true"),
                "data-unavailable": disabled.then_some("true"),
                "aria-label": name,
                onclick: move |event| {
                    if !disabled {
                        onclick.call(event);
                    }
                },
                Glyph { icon }
            }
            span { class: "tip", "aria-hidden": "true", "{name}" }
        }
    }
}

/// One game's last reward outcome; the reason uses the sanitized code's message only.
#[component]
fn GameHealthLine(game: AdminGameHealth) -> Element {
    let prefs = use_preferences();
    let (tone, status, label) = game_outcome(&game, prefs);
    let reason = game
        .last_run
        .as_ref()
        .and_then(|run| run.error_code.clone());
    rsx! {
        // Each part is an inline block, so a narrow column breaks between parts, not inside them.
        p { class: "run-state health-line {tone}",
            StatusMark { status, text: label }
            " · " span {
                if let Some(mark) = Icon::game_mark(&game.game_kind) { Glyph { icon: mark, class: "icon-sm" } " " }
                {game_name(&game.game_kind, prefs)}
            }
            if let Some(run) = &game.last_run {
                " · " span { time { datetime: "{run.ended_at}", {datetime_text(Some(&run.ended_at), prefs)} } }
            }
            if game.automatic { " · " span { {prefs.text("admin.automatic")} } }
        }
        if let Some(reason) = reason { p { class: "run-reason", {error_text(Some(&reason), prefs)} } }
    }
}

/// Style, status symbol and label of a game's health line: a pending HoYoLAB check wins
/// over the last run, which wins over having no run at all.
fn game_outcome(
    game: &AdminGameHealth,
    prefs: crate::app::preferences::Preferences,
) -> (&'static str, Status, String) {
    if game.setting_status == "action_required" {
        return (
            "error",
            Status::Warn,
            prefs.text("rewards.action_required").to_owned(),
        );
    }
    match &game.last_run {
        // A stopped run was cancelled on purpose (claiming turned off or the Cookie removed).
        Some(run) if run.state == "stopped" => ("", Status::Off, reward_label(&run.state, prefs)),
        Some(run) => (
            run_tone(&run.state),
            run_status(&run.state),
            reward_label(&run.state, prefs),
        ),
        None => (
            "",
            Status::Open,
            prefs.text("admin.no_reward_runs").to_owned(),
        ),
    }
}

/// A link row exists (also after the owner removed the Cookie).
fn linked(user: &UserView) -> bool {
    user.link_status
        .as_deref()
        .is_some_and(|status| status != "not_configured")
}

/// The server decides who needs attention; older servers without the flag mean "no".
fn needs_attention(user: &UserView) -> bool {
    user.needs_attention.unwrap_or(false)
}

/// Rows matching the name search and, when asked, only those needing attention.
/// The server's username rule (`auth::accounts::validate_username`): 1 to 64 ASCII letters,
/// digits, `.`, `_` or `-`.
fn username_ok(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn visible_users(users: &[UserView], search: &str, attention_only: bool) -> Vec<UserView> {
    let needle = search.trim().to_lowercase();
    users
        .iter()
        .filter(|user| needle.is_empty() || user.username.to_lowercase().contains(&needle))
        .filter(|user| !attention_only || needs_attention(user))
        .cloned()
        .collect()
}

fn link_label(status: Option<&str>, prefs: crate::app::preferences::Preferences) -> &'static str {
    prefs.text(match status {
        Some("verified") => "hoyolab.verified",
        Some("pending_verification") => "hoyolab.pending_verification",
        Some("cookie_invalid") => "dashboard.invalid",
        Some("removed") => "hoyolab.removed",
        Some("not_configured") => "hoyolab.not_configured",
        _ => "common.not_fetched",
    })
}

#[component]
fn DeleteUserDialog(
    state: Signal<AppState>,
    user: UserView,
    mut deleting: Signal<bool>,
) -> Element {
    let prefs = use_preferences();
    let mut current = use_signal(String::new);
    let mut confirmation = use_signal(String::new);
    use_effect(move || {
        let _generation = state.read().generation;
        current.set(String::new());
        confirmation.set(String::new());
    });
    let id = user.id;
    let password_id = format!("admin-delete-password-{id}");
    let confirm_id = format!("admin-delete-confirm-{id}");
    rsx! {
        ModalDialog { id: format!("admin-delete-{id}"), title: prefs.text("deletion.delete_user"), onclose: move |_| { current.set(String::new()); confirmation.set(String::new()); deleting.set(false); },
            div { class: "notice error danger-note",
                strong { {prefs.text("deletion.irreversible")} }
                p { {prefs.format("admin.deletion_consequences", &[("username", &user.username)])} }
            }
            Field { id: password_id.clone(), label: prefs.text("admin.your_current_password"),
                PasswordInput { id: password_id, value: current, autocomplete: "current-password" }
            }
            Field { id: confirm_id.clone(), label: prefs.text("admin.exact_target_username"),
                input { id: confirm_id, autocomplete: "off", value: "{confirmation}", oninput: move |event| confirmation.set(event.value()) }
            }
            div { class: "actions",
                Button { variant: ButtonVariant::Secondary, r#type: "button", onclick: move |_| { current.set(String::new()); confirmation.set(String::new()); deleting.set(false); }, {prefs.text("admin.cancel")} }
                Button { variant: ButtonVariant::Destructive, r#type: "button", disabled: current.read().is_empty() || *confirmation.read() != user.username, onclick: move |_| {
                    if !guard_user_change(state, user.id) || current.read().is_empty() || *confirmation.read() != user.username { return; }
                    let pass = std::mem::take(&mut *current.write());
                    let confirm = std::mem::take(&mut *confirmation.write());
                    spawn_action(state, move |generation| async move {
                        if !current_admin(state, generation) { return; }
                        match crate::api::send("DELETE", &format!("/admin/users/{id}"), Some(json!({"current_password": pass, "confirmation": confirm}))).await {
                            Ok(()) if current_admin(state, generation) => {
                                if let Ok(mut deleting) = deleting.try_write() { *deleting = false; }
                                set_status(state, "admin.user_deletion_accepted_completion_is_not_confirmed", "success");
                                if refresh_me(state).await && current_admin(state, generation) { load_admin_users(state).await; }
                            }
                            Ok(()) => {}
                            Err(error) if current_admin(state, generation) && error.is_unauthorized() => {
                                // A wrong actor password also returns 401; do not destroy a valid session.
                                if refresh_me(state).await && current_admin(state, generation) {
                                    set_status(state, "admin.check_your_current_password", "error");
                                }
                            }
                            Err(error) => admin_error(state, generation, error, "admin.user_deletion_was_not_accepted", "admin.please_sign_in_again"),
                        }
                    });
                }, {prefs.text("deletion.delete_user")} }
            }
        }
    }
}

#[component]
fn CredentialDialog(
    state: Signal<AppState>,
    mut result: Signal<Option<CredentialResult>>,
) -> Element {
    let prefs = use_preferences();
    use_drop(move || {
        if let Ok(mut value) = result.try_write() {
            *value = None;
        }
    });
    rsx! {
        ModalDialog { id: "admin-credential-result", title: prefs.text("admin.temporary_password_issued"), onclose: move |_| result.set(None),
            if let Some(value) = result.read().as_ref() {
                dl { class: "metric-list", dt { {prefs.text("admin.username")} } dd { "{value.username}" } }
                Field { id: "admin-generated-password", label: prefs.text("admin.temporary_password"),
                    output { id: "admin-generated-password", class: "generated-password", "aria-describedby": "admin-generated-password-note", "{value.secret}" }
                    p { id: "admin-generated-password-note", class: "field-hint", {prefs.text("admin.temporary_password_shown_once")} }
                }
                p { role: "status", "aria-live": "polite",
                    {match value.copy {
                        CopyState::Ready => "",
                        CopyState::Pending => prefs.text("admin.copying"),
                        CopyState::Copied => prefs.text("admin.copied"),
                        CopyState::Failed => prefs.text("admin.could_not_copy_try_again"),
                    }}
                }
                div { class: "actions",
                    Button { variant: ButtonVariant::Secondary, r#type: "button", disabled: value.copy == CopyState::Pending, onclick: move |_| {
                        let generation = state.read().generation;
                        if !current_admin(state, generation) { result.set(None); return; }
                        let candidate = {
                            let mut write = result.write();
                            let Some(value) = write.as_mut() else { return; };
                            if value.generation != generation || value.copy == CopyState::Pending { return; }
                            value.copy = CopyState::Pending;
                            value.secret.clone()
                        };
                        // Scope-bound task is cancelled when this dialog unmounts.
                        spawn(async move {
                            let outcome = credentials::copy(&candidate).await;
                            if !current_admin(state, generation) { return; }
                            if let Some(value) = result.write().as_mut().filter(|value| value.generation == generation) {
                                value.copy = CopyState::after_write(outcome);
                            }
                        });
                    }, {prefs.text("admin.copy")} }
                    Button { r#type: "button", onclick: move |_| result.set(None), {prefs.text("admin.close")} }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames_follow_the_server_rule() {
        assert!(username_ok("synthetic.user_1-a"));
        assert!(username_ok(&"a".repeat(64)));
        assert!(!username_ok(""));
        assert!(!username_ok(&"a".repeat(65)));
        assert!(!username_ok("with space"));
        assert!(!username_ok("caf\u{e9}"));
    }

    fn user(id: u128, active: bool, is_admin: bool) -> UserView {
        UserView {
            id: uuid::Uuid::from_u128(id),
            username: "mock-user".into(),
            active,
            is_admin,
            must_change_password: false,
            last_login_at: None,
            created_at: None,
            link_status: None,
            automatic_claims: None,
            needs_attention: None,
            hoyolab: None,
        }
    }

    #[test]
    fn listing_rows_with_link_health_deserialize_and_older_rows_default_to_no_attention() {
        let row: UserView = serde_json::from_value(json!({
            "id": uuid::Uuid::from_u128(1), "username": "mock-user", "is_admin": false,
            "active": true, "must_change_password": false, "last_login_at": null,
            "created_at": "2026-11-01T00:00:00Z", "link_status": "verified",
            "automatic_claims": 1, "needs_attention": true,
            "hoyolab": {"verified_at": null, "status_fetched_at": "2026-11-09T01:00:00Z",
                "games": [{"game_kind": "genshin", "automatic": true, "setting_status": "ready",
                    "last_run": {"state": "failed", "ended_at": "2026-11-09T00:00:00Z", "error_code": "network"}}]}
        }))
        .unwrap();
        assert!(needs_attention(&row));
        assert!(linked(&row));
        let games = &row.hoyolab.as_ref().unwrap().games;
        assert_eq!(
            games[0].last_run.as_ref().unwrap().error_code.as_deref(),
            Some("network")
        );
        let old = user(2, true, false);
        assert!(!needs_attention(&old));
        assert!(!linked(&old));
    }

    #[test]
    fn user_filter_combines_name_search_and_attention() {
        let mut alice = user(1, true, false);
        alice.username = "Alice".into();
        alice.needs_attention = Some(true);
        let mut bob = user(2, true, false);
        bob.username = "bob".into();
        bob.needs_attention = Some(false);
        let carol = UserView {
            username: "carol".into(),
            ..user(3, true, false)
        };
        let users = [alice, bob, carol];
        let names =
            |rows: Vec<UserView>| rows.into_iter().map(|row| row.username).collect::<Vec<_>>();
        assert_eq!(
            names(visible_users(&users, "", false)),
            ["Alice", "bob", "carol"]
        );
        assert_eq!(names(visible_users(&users, "", true)), ["Alice"]);
        assert_eq!(names(visible_users(&users, " ALI ", false)), ["Alice"]);
        assert!(visible_users(&users, "bob", true).is_empty());
    }

    #[test]
    fn game_health_prefers_pending_checks_then_the_last_run() {
        let ui = crate::app::preferences::Preferences::default();
        let mut game = AdminGameHealth {
            game_kind: "starrail".into(),
            automatic: false,
            setting_status: "ready".into(),
            last_run: None,
        };
        assert_eq!(
            game_outcome(&game, ui),
            ("", Status::Open, ui.text("admin.no_reward_runs").to_owned())
        );
        game.last_run = Some(crate::models::AdminLastRun {
            state: "already_claimed".into(),
            ended_at: "2026-11-09T00:00:00Z".into(),
            error_code: None,
        });
        assert_eq!(
            game_outcome(&game, ui),
            (
                "success",
                Status::Done,
                ui.text("rewards.already_claimed").to_owned()
            )
        );
        game.last_run.as_mut().unwrap().state = "stopped".into();
        assert_eq!(
            game_outcome(&game, ui),
            ("", Status::Off, ui.text("dashboard.stopped").to_owned())
        );
        game.last_run.as_mut().unwrap().state = "unknown".into();
        assert_eq!(
            game_outcome(&game, ui),
            (
                "error",
                Status::Warn,
                ui.text("dashboard.unknown_outcome").to_owned()
            )
        );
        game.setting_status = "action_required".into();
        assert_eq!(
            game_outcome(&game, ui),
            (
                "error",
                Status::Warn,
                ui.text("rewards.action_required").to_owned()
            )
        );
    }

    #[test]
    fn recorded_audit_actions_have_their_own_labels() {
        let ui = crate::app::preferences::Preferences::default();
        let other = ui.text("audit.other");
        // Every action the server writes to account_audit (src/dashboard/auth, admin, rewards).
        for action in [
            "bootstrap_admin",
            "signed_in",
            "sign_in_failed",
            "password_changed",
            "password_reset",
            "api_token_created",
            "api_token_revoked",
            "user_created",
            "user_enabled",
            "user_disabled",
            "admin_granted",
            "admin_revoked",
            "user_deletion_requested",
            "hoyolab_cookie_submitted",
            "hoyolab_cookie_verified",
            "hoyolab_cookie_removed",
            "passkey_registered",
            "passkey_deleted",
            "reward_delete_checked",
        ] {
            assert_ne!(audit_action(action, ui), other, "{action}");
        }
        assert_eq!(audit_action("sign_in_failed", ui), "ログイン失敗");
        assert_eq!(audit_action("future_action", ui), other);
    }

    #[test]
    fn only_another_active_admin_removes_last_admin_protection() {
        let target = user(1, true, true);
        assert!(protected_last_admin(
            &target,
            &[target.clone(), user(2, false, true), user(3, true, false)]
        ));
        assert!(!protected_last_admin(
            &target,
            &[target.clone(), user(2, true, true)]
        ));
        assert!(!protected_last_admin(&user(4, false, true), &[]));
    }

    #[test]
    fn lifecycle_guard_reports_last_admin_only_on_attempt_and_rechecks_current_rows() {
        fn check() -> Element {
            let mut state = use_signal(|| AppState::new(Page::Admin));
            let target = user(1, true, true);
            state.write().phase = Phase::SignedIn;
            state.write().me = Some(
                serde_json::from_value(json!({
                    "id": target.id, "username": "mock-admin", "is_admin": true,
                    "active": true, "must_change_password": false,
                    "onboarding": {"password_change_required": false, "cookie_setup_complete": true,
                        "cookie_status": "verified", "verification_available": false},
                    "capabilities": {"reward_posting_available": false}
                }))
                .unwrap(),
            );
            state.write().admin_users = Some(vec![target.clone()]);
            assert!(state.read().status.is_none());
            assert!(!guard_user_change(state, target.id));
            {
                let read = state.read();
                let status = read.status.as_ref().unwrap();
                assert_eq!(
                    status.message_key,
                    "admin.the_last_active_administrator_cannot_be_disabled_or_deleted"
                );
                assert_eq!(status.kind, "error");
            }
            // Another active admin removes last-admin protection, not self protection.
            state
                .write()
                .admin_users
                .as_mut()
                .unwrap()
                .push(user(2, true, true));
            state.write().status = None;
            assert!(!guard_user_change(state, target.id));
            assert!(state.read().status.is_none());
            assert!(guard_user_change(state, uuid::Uuid::from_u128(2)));
            // Recheck refreshed rows, including changes since a delete dialog opened.
            state.write().admin_users.as_mut().unwrap()[0].is_admin = false;
            assert!(!guard_user_change(state, uuid::Uuid::from_u128(2)));
            assert!(state.read().status.is_some());
            state.write().status = None;
            state.write().busy = true;
            assert!(!guard_user_change(state, uuid::Uuid::from_u128(2)));
            assert!(state.read().status.is_none());
            state.write().busy = false;
            assert!(!guard_user_change(state, uuid::Uuid::from_u128(99)));
            state.write().phase = Phase::SignedOut;
            assert!(!guard_user_change(state, uuid::Uuid::from_u128(2)));
            assert!(state.read().status.is_none());
            rsx! {}
        }
        VirtualDom::new(check).rebuild_in_place();
    }

    #[test]
    fn administrator_actions_require_signed_in_active_password_ready_actor() {
        fn check() -> Element {
            let mut state = use_signal(|| AppState::new(crate::app::state::Page::Admin));
            assert!(!is_admin(state));
            state.write().phase = Phase::SignedIn;
            assert!(!is_admin(state));
            let actor: crate::models::MeView = serde_json::from_value(json!({
                "id": uuid::Uuid::from_u128(1), "username": "mock-admin", "is_admin": true,
                "active": true, "must_change_password": false,
                "onboarding": {"password_change_required": false, "cookie_setup_complete": false,
                    "cookie_status": "pending", "verification_available": false},
                "capabilities": {"reward_posting_available": false}
            }))
            .unwrap();
            state.write().me = Some(actor);
            assert!(current_admin(state, 0)); // Cookie setup is gated by the shell, not here.
            assert!(!current_admin(state, 1));
            state.write().me.as_mut().unwrap().is_admin = false;
            assert!(!is_admin(state));
            state.write().me.as_mut().unwrap().is_admin = true;
            state.write().me.as_mut().unwrap().active = false;
            assert!(!is_admin(state));
            state.write().me.as_mut().unwrap().active = true;
            state
                .write()
                .me
                .as_mut()
                .unwrap()
                .onboarding
                .password_change_required = true;
            assert!(!is_admin(state));
            rsx! {}
        }
        VirtualDom::new(check).rebuild_in_place();
    }
}
