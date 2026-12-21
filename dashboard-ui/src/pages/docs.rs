use super::icons::{Glyph, Icon};
use super::shell::{CONTENT_ID, Header, SkipLink, Status};
use crate::app::data::load_docs;
use crate::app::preferences::use_preferences;
use crate::app::state::AppState;
use crate::components::{Button, ButtonVariant, Card, CardContent};
use dioxus::prelude::*;
use serde_json::Value;

#[component]
pub(in crate::app) fn DocsPage(mut state: Signal<AppState>) -> Element {
    let ui = use_preferences();
    use_future(move || async move {
        load_docs(state).await;
    });
    let doc = state.read().openapi.clone();
    let error = state.read().openapi_error.clone();
    rsx! {
        SkipLink {}
        Header { state }
        main { class: "container docs-page", id: CONTENT_ID, tabindex: "-1",
            Status { state }
            div { class: "page-stack",
                h1 { {ui.text("docs.title")} }
                Card {
                    CardContent {
                        if let Some(doc) = doc {
                            if let Some(error) = &error {
                                p { class: "warning", role: "alert", {ui.text(error)} }
                            }
                            OpenApiSummary { doc }
                        } else if let Some(error) = error {
                            div { class: "warning load-error", role: "alert",
                                Glyph { icon: Icon::Failed }
                                span { {ui.text(&error)} }
                                Button { variant: ButtonVariant::Secondary, r#type: "button",
                                    onclick: move |_| {
                                        state.write().openapi_error = None;
                                        spawn(async move { load_docs(state).await; });
                                    },
                                    {ui.text("common.retry")}
                                }
                            }
                        } else {
                            p { {ui.text("docs.loading")} }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn OpenApiSummary(doc: Value) -> Element {
    let ui = use_preferences();
    let title = doc
        .pointer("/info/title")
        .and_then(Value::as_str)
        .unwrap_or(ui.text("docs.default_title"))
        .to_owned();
    let version = doc
        .pointer("/info/version")
        .and_then(Value::as_str)
        .unwrap_or(ui.text("docs.unknown_version"))
        .to_owned();
    let paths: Vec<(String, Vec<String>)> = doc
        .get("paths")
        .and_then(Value::as_object)
        .map(|map| {
            let mut rows: Vec<_> = map
                .iter()
                .map(|(path, methods)| {
                    let methods = methods
                        .as_object()
                        .map(|obj| obj.keys().map(|k| k.to_uppercase()).collect())
                        .unwrap_or_default();
                    (path.clone(), methods)
                })
                .collect();
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            rows
        })
        .unwrap_or_default();
    rsx! {
        div { class: "docs-summary",
            h2 { id: "docs-api-title", "{title}" }
            p { {ui.format("docs.version", &[("version", &version)])} }
            div { class: "table-wrap", role: "region", tabindex: "0", "aria-labelledby": "docs-api-title",
                table { "aria-labelledby": "docs-api-title",
                    thead { tr { th { scope: "col", {ui.text("docs.path")} } th { scope: "col", {ui.text("docs.methods")} } } }
                    tbody { for (path, methods) in paths { tr { td { code { "{path}" } } td { {methods.join(", ")} } } } }
                }
            }
        }
    }
}
