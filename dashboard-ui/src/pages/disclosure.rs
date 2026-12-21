//! The two shared ways to keep text and long lists out of the way until asked for:
//! `Fold`, a long or growing section closed behind one header row with its count, and
//! `HelpTip`, the (?) button next to a label that shows a short explanation below it.
//! `PRODUCT.md`/`DESIGN.md` state when to use which.
use super::icons::{Glyph, Icon};
use crate::app::preferences::use_preferences;
use crate::app::sections;
use dioxus::prelude::*;

/// A long or growing section (run histories, logs, lists, history timelines) folded behind
/// one header row: closed by default, its title with the item count (`count`, "(12)") or a
/// short value (`aside`), and a chevron. The open state is remembered per `section` on this
/// device (`app::sections`) and read before the first paint, so the page does not jump.
/// The content stays in the document while closed, so `aria-describedby` targets survive.
/// The state is read once per mounted `Fold`: give it a `key` from `section` where one
/// component could show different sections. Opening it another way (the browser's
/// find-in-page) is not tracked; the next press of the header then only syncs the state.
/// Warnings and errors about the section belong outside it: they must stay visible.
#[component]
pub(super) fn Fold(
    /// Stable name of the section, unique in the app ("dashboard/cap-history/genshin": page,
    /// section, and the game where there is one; no dots, which mark catalogue keys): the
    /// remembered state and the `data-section` attribute use it.
    section: String,
    title: String,
    #[props(default)] icon: Option<Icon>,
    #[props(default)] count: Option<usize>,
    /// A short value shown at the end of the header row instead of (or next to) a count,
    /// such as a total.
    #[props(default)]
    aside: Option<String>,
    #[props(default)] class: &'static str,
    children: Element,
) -> Element {
    let initial = section.clone();
    let mut open = use_signal(move || sections::remembered(&initial).unwrap_or(false));
    let key = section.clone();
    rsx! {
        details { class: "fold {class}", "data-section": "{section}", open: open(),
            summary {
                onclick: move |event| {
                    // The page owns the state; a native toggle that still runs goes the same way.
                    event.prevent_default();
                    let next = !open();
                    open.set(next);
                    sections::remember(&key, next);
                },
                if let Some(icon) = icon { Glyph { icon } }
                span { class: "fold-title", "{title}" }
                if let Some(count) = count { span { class: "fold-count", "({count})" } }
                if let Some(aside) = aside { strong { class: "fold-aside", "{aside}" } }
                Glyph { icon: Icon::Chevron, class: "chevron" }
            }
            div { class: "fold-body", {children} }
        }
    }
}

/// The (?) help next to an item's label: a round button (44px target) that opens a short
/// explanation right below it, a toggletip. A second press, Escape, or a press anywhere
/// else closes it, and so does Back in the app; the text is announced when it opens (it is
/// inserted into a live region). Not a `title` tooltip, which touch screens cannot reach.
/// `id` must be unique on the page; `label` is the item's visible label and names the
/// button (`common.help`).
/// Keep the text to what the feature does in one or two short sentences, or short numbered
/// steps for a procedure the user must follow.
#[component]
pub(super) fn HelpTip(id: String, label: &'static str, children: Element) -> Element {
    let ui = use_preferences();
    let mut open = use_signal(|| false);
    let button_id = format!("{id}-button");
    let live_id = format!("{id}-live");
    let tip_id = format!("{id}-tip");
    #[cfg(target_arch = "wasm32")]
    let _outside = {
        let wrapper = id.clone();
        use_hook(move || close_on_outside_or_dismiss(open, wrapper))
    };
    #[cfg(feature = "mobile")]
    use_back_closes_tip(open);
    let shown = tip_id.clone();
    use_effect(move || {
        if open() {
            keep_in_view(&shown);
        }
    });
    rsx! {
        span { class: "help", id: "{id}", "data-open": open(),
            onkeydown: move |event: KeyboardEvent| {
                if event.key() == Key::Escape && open() {
                    event.prevent_default();
                    open.set(false);
                }
            },
            // The app's WebView focuses a pressed button, so leaving it is a press elsewhere
            // (the tip itself takes no focus, so a press on its text closes it too).
            onfocusout: move |_| {
                if cfg!(feature = "mobile") {
                    open.set(false);
                }
            },
            button { r#type: "button", class: "help-button", id: button_id,
                "aria-expanded": open(), "aria-controls": live_id.clone(),
                "aria-label": ui.format("common.help", &[("label", label)]),
                onclick: move |_| open.toggle(),
                Glyph { icon: Icon::Help }
            }
            span { class: "help-live", id: live_id, role: "status",
                if open() { span { class: "help-tip", id: tip_id, {children} } }
            }
        }
    }
}

/// In the app, Back closes an open `HelpTip` first, as Escape does, instead of leaving the
/// screen: the open tip registers with the Back stack like a dialog.
#[cfg(feature = "mobile")]
fn use_back_closes_tip(mut open: Signal<bool>) {
    use std::{cell::Cell, rc::Rc};
    let entry = use_hook(|| Rc::new(Cell::new(None::<u64>)));
    let registered = Rc::clone(&entry);
    use_effect(move || match (open(), registered.get()) {
        (true, None) => registered.set(Some(crate::mobile::back::register(
            true,
            EventHandler::new(move |_| open.set(false)),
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

/// Closes an open `HelpTip` on an outside pointer press, focus moving outside it, or
/// Escape anywhere in the document (the browser build; the app closes on focus leaving
/// and Back instead).
#[cfg(target_arch = "wasm32")]
fn close_on_outside_or_dismiss(
    mut open: Signal<bool>,
    wrapper: String,
) -> Vec<std::rc::Rc<crate::app::browser::Listener>> {
    use wasm_bindgen::JsCast;
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return Vec::new();
    };
    fn is_outside(lookup: &web_sys::Document, id: &str, event: &web_sys::Event) -> bool {
        use wasm_bindgen::JsCast;
        let target = event
            .target()
            .and_then(|target| target.dyn_into::<web_sys::Node>().ok());
        !lookup
            .get_element_by_id(id)
            .is_some_and(|help| help.contains(target.as_ref()))
    }
    let mut listeners = Vec::new();
    for event_name in ["pointerdown", "focusin"] {
        let lookup = document.clone();
        let id = wrapper.clone();
        if let Some(listener) =
            crate::app::browser::listen(document.clone().into(), event_name, move |event| {
                if *open.peek() && is_outside(&lookup, &id, &event) {
                    open.set(false);
                }
            })
        {
            listeners.push(listener);
        }
    }
    if let Some(listener) = crate::app::browser::listen(document.into(), "keydown", move |event| {
        if !*open.peek() {
            return;
        }
        let escape = event
            .dyn_ref::<web_sys::KeyboardEvent>()
            .is_some_and(|key| key.key() == "Escape");
        if escape {
            event.prevent_default();
            open.set(false);
        }
    }) {
        listeners.push(listener);
    }
    listeners
}

/// Shifts a just-opened popover sideways so it stays inside the viewport with an 8px
/// margin (a CSSOM `translate`; the CSP blocks only inline style attributes).
fn keep_in_view(id: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let (Some(tip), Some(root)) = (
            document
                .get_element_by_id(id)
                .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()),
            document.document_element(),
        ) else {
            return;
        };
        let style = tip.style();
        let _ = style.remove_property("translate");
        let rect = tip.get_bounding_client_rect();
        let shift = horizontal_shift(rect.left(), rect.right(), f64::from(root.client_width()));
        if shift != 0.0 {
            let _ = style.set_property("translate", &format!("{shift}px 0"));
        }
    }
    #[cfg(feature = "mobile")]
    crate::mobile::dom::keep_in_view(id);
    let _ = id;
}

/// How far to move a box spanning `left..right` so it keeps an 8px margin inside a
/// viewport of `width`; the start edge wins when the box is wider than the room.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
fn horizontal_shift(left: f64, right: f64, width: f64) -> f64 {
    const MARGIN: f64 = 8.0;
    let mut shift = 0.0;
    if right > width - MARGIN {
        shift = width - MARGIN - right;
    }
    if left + shift < MARGIN {
        shift = MARGIN - left;
    }
    shift
}

#[cfg(test)]
mod tests {
    use super::horizontal_shift;

    #[test]
    fn a_popover_moves_only_as_far_as_needed_to_stay_inside() {
        assert_eq!(horizontal_shift(20.0, 300.0, 360.0), 0.0, "fits");
        assert_eq!(
            horizontal_shift(200.0, 500.0, 360.0),
            -148.0,
            "past the end"
        );
        assert_eq!(horizontal_shift(2.0, 200.0, 360.0), 6.0, "past the start");
        assert_eq!(
            horizontal_shift(100.0, 500.0, 300.0),
            -92.0,
            "wider than the room: the start edge stays visible"
        );
    }
}
