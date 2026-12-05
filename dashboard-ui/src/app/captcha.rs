//! The Geetest widget of the HoYoverse login's CAPTCHA step
//! (`assets/hoyoverse-captcha.js`). The browser build loads that file from its own origin
//! (the CSP allows no eval) and reads its `ahd-captcha` events through `browser::listen`;
//! the app evaluates the same file (`mobile::dom::Captcha`). Only the widget's events and
//! its result reach Rust: AHD never solves the check.
use super::hoyoverse_login::Challenge;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(target_arch = "wasm32")]
static SCRIPT: Asset = asset!(
    "/assets/hoyoverse-captcha.js",
    AssetOptions::js().with_minify(false)
);

/// What the widget reports.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum CaptchaEvent {
    /// Drawn: Geetest's popup is open.
    Ready,
    /// Solved; the widget's `getValidate()` fields.
    Solved { result: Map<String, Value> },
    /// The widget failed after it was shown (usually an expired check).
    Failed,
    /// The widget could not be loaded.
    LoadFailed,
    /// The owner closed the popup without solving it.
    Closed,
}

#[derive(Deserialize)]
struct Envelope {
    token: u64,
    #[serde(flatten)]
    event: CaptchaEvent,
}

/// An event of the widget started with `token`; events of an earlier widget are dropped.
fn parse_event(token: u64, raw: &Value) -> Option<CaptchaEvent> {
    serde_json::from_value::<Envelope>(raw.clone())
        .ok()
        .filter(|envelope| envelope.token == token)
        .map(|envelope| envelope.event)
}

#[derive(Serialize)]
struct WidgetSpec<'a> {
    token: u64,
    #[serde(flatten)]
    challenge: &'a Challenge,
    lang: &'a str,
}

/// Opens Geetest's popup again after the owner closed it.
#[derive(Clone, Copy)]
pub(crate) struct CaptchaHandle;

impl CaptchaHandle {
    pub(crate) fn open(self) {
        #[cfg(target_arch = "wasm32")]
        web::open();
        #[cfg(feature = "mobile")]
        crate::mobile::dom::Captcha::open();
    }

    /// Closes Geetest's popup through its own close control (the app's Back key).
    #[cfg(feature = "mobile")]
    pub(crate) fn close(self) {
        crate::mobile::dom::Captcha::close();
    }
}

/// Shows `challenge` in Geetest's widget while the calling component is mounted and
/// reports its events; key the component by the flow's `captcha_round` so every new check
/// starts a new widget. Unmounting removes the widget.
pub(crate) fn use_captcha(
    challenge: Challenge,
    language: &'static str,
    on_event: EventHandler<CaptchaEvent>,
) -> CaptchaHandle {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let token = use_hook(|| NEXT.fetch_add(1, Ordering::Relaxed));
    let spec = serde_json::to_string(&WidgetSpec {
        token,
        challenge: &challenge,
        lang: language,
    })
    .unwrap_or_default();
    let deliver = move |raw: Value| {
        if let Some(event) = parse_event(token, &raw) {
            on_event.call(event);
        }
    };
    #[cfg(target_arch = "wasm32")]
    {
        let _listeners = use_hook(move || {
            let events = web::listen(deliver);
            let load = web::start(token, &spec, deliver);
            (events, load)
        });
        use_drop(move || web::stop(token));
    }
    #[cfg(feature = "mobile")]
    {
        let _widget = use_hook(move || {
            std::rc::Rc::new(crate::mobile::dom::Captcha::start(token, &spec, deliver))
        });
    }
    #[cfg(not(any(target_arch = "wasm32", feature = "mobile")))]
    let _ = (spec, deliver);
    CaptchaHandle
}

#[cfg(target_arch = "wasm32")]
mod web {
    use serde_json::Value;
    use wasm_bindgen::{JsCast, JsValue};

    const SCRIPT_ID: &str = "ahd-captcha-script";

    fn api() -> Option<js_sys::Object> {
        let window = web_sys::window()?;
        js_sys::Reflect::get(&window, &JsValue::from_str("ahdCaptcha"))
            .ok()?
            .dyn_into::<js_sys::Object>()
            .ok()
    }

    fn method(api: &js_sys::Object, name: &str) -> Option<js_sys::Function> {
        js_sys::Reflect::get(api, &JsValue::from_str(name))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()
    }

    /// Opens Geetest's popup of the current widget again.
    pub(super) fn open() {
        if let Some(api) = api()
            && let Some(open) = method(&api, "open")
        {
            let _ = open.call0(&api);
        }
    }

    /// Stops the widget started with `token` (a newer one is left alone), or drops its start
    /// when it still waits for the script.
    pub(super) fn stop(token: u64) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let pending = JsValue::from_str("__ahdCaptchaPending");
        let waiting = js_sys::Reflect::get(&window, &pending)
            .ok()
            .and_then(|spec| js_sys::Reflect::get(&spec, &JsValue::from_str("token")).ok())
            .and_then(|value| value.as_f64());
        if waiting == Some(token as f64) {
            let _ = js_sys::Reflect::delete_property(&window, &pending);
        }
        if let Some(api) = api()
            && let Some(stop) = method(&api, "stop")
        {
            let _ = stop.call1(&api, &JsValue::from_f64(token as f64));
        }
    }

    /// Starts the widget, loading the script (same origin) first if needed; the script
    /// picks up a start that waited for it. When the script cannot load, the widget
    /// reports `load_failed` and the next start tries again.
    pub(super) fn start(
        token: u64,
        spec: &str,
        mut deliver: impl FnMut(Value) + 'static,
    ) -> Option<std::rc::Rc<crate::app::browser::Listener>> {
        let window = web_sys::window()?;
        let spec = js_sys::JSON::parse(spec).ok()?;
        if let Some(api) = api()
            && let Some(start) = method(&api, "start")
        {
            let _ = start.call1(&api, &spec);
            return None;
        }
        let _ = js_sys::Reflect::set(&window, &JsValue::from_str("__ahdCaptchaPending"), &spec);
        let document = window.document()?;
        // The tag of an earlier widget whose script has not loaded yet: its error listener
        // went away with that widget, so this start inserts a tag with its own (the script
        // runs once even if both load, and picks up the pending start).
        if let Some(earlier) = document.get_element_by_id(SCRIPT_ID) {
            earlier.remove();
        }
        let script = document.create_element("script").ok()?;
        script.set_id(SCRIPT_ID);
        let _ = script.set_attribute("src", &super::SCRIPT.to_string());
        let failed = script.clone();
        let listener = crate::app::browser::listen(script.clone().into(), "error", move |_| {
            failed.remove();
            deliver(serde_json::json!({"token": token, "kind": "load_failed"}));
        });
        document.head()?.append_child(&script).ok()?;
        listener
    }

    /// The widget's events, run as a Dioxus handler of the calling hook.
    pub(super) fn listen(
        mut deliver: impl FnMut(Value) + 'static,
    ) -> Option<std::rc::Rc<crate::app::browser::Listener>> {
        let document = web_sys::window()?.document()?;
        crate::app::browser::listen(document.into(), "ahd-captcha", move |event| {
            let detail = event
                .dyn_ref::<web_sys::CustomEvent>()
                .map(web_sys::CustomEvent::detail)
                .and_then(|detail| js_sys::JSON::stringify(&detail).ok())
                .and_then(|text| text.as_string())
                .and_then(|text| serde_json::from_str::<Value>(&text).ok());
            if let Some(detail) = detail {
                deliver(detail);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_events_of_the_current_widget_are_delivered() {
        assert_eq!(
            parse_event(2, &json!({"token": 2, "kind": "ready"})),
            Some(CaptchaEvent::Ready)
        );
        assert_eq!(parse_event(2, &json!({"token": 1, "kind": "ready"})), None);
        assert_eq!(
            parse_event(2, &json!({"token": 2, "kind": "synthetic"})),
            None
        );
        let solved = parse_event(
            3,
            &json!({"token": 3, "kind": "solved", "result": {"lot_number": "l"}}),
        );
        assert!(
            matches!(solved, Some(CaptchaEvent::Solved { result }) if result["lot_number"] == "l")
        );
        assert_eq!(
            parse_event(3, &json!({"token": 3, "kind": "load_failed"})),
            Some(CaptchaEvent::LoadFailed)
        );
    }

    #[test]
    fn the_widget_spec_flattens_the_challenge_with_its_token() {
        let challenge: Challenge = serde_json::from_value(json!({
            "version": 3, "session_id": "s", "gt": "g", "challenge": "c", "new_captcha": true,
            "captcha_id": null, "risk_type": null, "user_info": null, "api_server": "api-na.geetest.com"
        }))
        .unwrap();
        let spec = serde_json::to_value(WidgetSpec {
            token: 7,
            challenge: &challenge,
            lang: "ja",
        })
        .unwrap();
        assert_eq!(spec["token"], 7);
        assert_eq!(spec["gt"], "g");
        assert_eq!(spec["api_server"], "api-na.geetest.com");
        assert_eq!(spec["lang"], "ja");
    }
}
