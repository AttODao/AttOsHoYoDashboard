use super::common::{LoadError, Skeleton, game_name, reset_checked};
use super::icons::{Glyph, Icon, Status, StatusMark};
use crate::app::actions::{handle_api_error_for, spawn_action};
use crate::app::data::load_accounts;
use crate::app::display::datetime_text;
use crate::app::preferences::use_preferences;
use crate::app::state::{AppState, generation_matches, set_status};
use dioxus::prelude::*;
use serde_json::json;

#[component]
pub(super) fn UidsPage(state: Signal<AppState>) -> Element {
    let preferences = use_preferences();
    rsx! {
        // One small card per UID, side by side where the width allows.
        div { class: "settings-grid three",
            h2 { {preferences.text("accounts.game_visibility")} }
            if let Some(error) = state.read().accounts_error.clone() { div { class: "wide", LoadError { state, message: preferences.text(&error) } } }
            AccountTable { state }
        }
    }
}

#[component]
fn AccountTable(state: Signal<AppState>) -> Element {
    let preferences = use_preferences();
    let Some(accounts) = state.read().accounts.clone() else {
        // A failed first load already shows its warning above.
        return rsx! {
            if state.read().accounts_error.is_none() {
                section { class: "panel wide", Skeleton { label: preferences.text("accounts.loading_game_accounts"), rows: 2 } }
            }
        };
    };
    rsx! {
        if accounts.is_empty() && state.read().accounts_error.is_none() {
            section { class: "panel wide", p { {preferences.text("accounts.no_game_accounts_returned")} } }
        } else {
                for account in accounts {
                    section { class: "panel account-card", key: "{account.id}",
                        div {
                            h3 { class: "icon-title",
                                if let Some(mark) = Icon::game_mark(&account.game_kind) { Glyph { icon: mark } }
                                {game_name(&account.game_kind, preferences)}
                            }
                            p { {preferences.format("accounts.identity", &[("uid", if account.game_uid.is_empty() { preferences.text("accounts.missing") } else { &account.game_uid }), ("region", &account.region)])} }
                            p {
                                StatusMark {
                                    status: if account.detected { Status::Done } else { Status::Open },
                                    text: format!("{} · {}", preferences.text("accounts.detected"), if account.detected { preferences.text("accounts.yes") } else { preferences.text("accounts.no") }),
                                }
                                " · " {preferences.text("accounts.last_detected")} " · "
                                time { datetime: "{account.last_detected_at}", {datetime_text(Some(&account.last_detected_at), preferences)} }
                            }
                        }
                        label { class: "checkbox-row", r#for: "account-visible-{account.id}",
                            input { id: "account-visible-{account.id}", r#type: "checkbox", checked: account.visible,
                                disabled: !state.read().ready(),
                                "aria-label": preferences.format("accounts.visible_label", &[("game", game_name(&account.game_kind, preferences)), ("uid", &account.game_uid)]),
                                onchange: move |event| {
                                    let id = account.id;
                                    let visible = event.checked();
                                    if !state.read().ready() { return; }
                                    spawn_action(state, move |generation| async move {
                                        match crate::api::send("PATCH", &format!("/game-accounts/{id}"), Some(json!({"visible": visible}))).await {
                                            Ok(()) if generation_matches(state, generation) => {
                                                set_status(state, "accounts.visibility_updated", "success");
                                                load_accounts(state).await;
                                            }
                                            Ok(()) => {}
                                            Err(error) => handle_api_error_for(state, generation, error),
                                        }
                                        let stored = state.read().account_rows().iter().find(|row| row.id == id).map(|row| row.visible);
                                        if let Some(stored) = stored { reset_checked(&format!("account-visible-{id}"), stored); }
                                    });
                                }
                            }
                            {preferences.text("accounts.visible")}
                        }
                    }
                }
        }
    }
}
