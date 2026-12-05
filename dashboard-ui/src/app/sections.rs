//! Whether each folded page section (`pages::disclosure::Fold`) was left open, remembered per
//! section on this device only: `localStorage` in the browser, a small file in the app's
//! private storage in the app. Never a cookie and never sent to the server.

/// Browser storage key of one section's state.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn storage_key(section: &str) -> String {
    format!("ahd-section:{section}")
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn stored_value(open: bool) -> &'static str {
    if open { "open" } else { "closed" }
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn parse_value(value: &str) -> Option<bool> {
    match value {
        "open" => Some(true),
        "closed" => Some(false),
        _ => None,
    }
}

/// The app keeps every section in one JSON object of `section -> open`.
#[cfg(any(feature = "mobile", test))]
const APP_FILE: &str = "sections.json";

#[cfg(any(feature = "mobile", test))]
fn app_state(saved: Option<&str>, section: &str) -> Option<bool> {
    let map: std::collections::BTreeMap<String, bool> = serde_json::from_str(saved?).ok()?;
    map.get(section).copied()
}

/// `saved` with `section` set to `open`; an unreadable file starts over.
#[cfg(any(feature = "mobile", test))]
fn app_update(saved: Option<&str>, section: &str, open: bool) -> String {
    let mut map: std::collections::BTreeMap<String, bool> = saved
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default();
    map.insert(section.to_owned(), open);
    serde_json::to_string(&map).unwrap_or_else(|_| "{}".to_owned())
}

/// The remembered state of `section`, or `None` when it was never toggled here.
pub(super) fn remembered(section: &str) -> Option<bool> {
    #[cfg(target_arch = "wasm32")]
    {
        let storage = web_sys::window()?.local_storage().ok()??;
        let value = storage.get_item(&storage_key(section)).ok()??;
        parse_value(&value)
    }
    #[cfg(feature = "mobile")]
    {
        app_state(crate::mobile::storage::read(APP_FILE).as_deref(), section)
    }
    #[cfg(not(any(target_arch = "wasm32", feature = "mobile")))]
    {
        let _ = section;
        None
    }
}

/// Remembers that `section` is now open or closed. Storage errors are ignored: the
/// section then simply starts closed next time.
pub(super) fn remember(section: &str, open: bool) {
    #[cfg(target_arch = "wasm32")]
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(&storage_key(section), stored_value(open));
    }
    #[cfg(feature = "mobile")]
    {
        let saved = crate::mobile::storage::read(APP_FILE);
        let _ =
            crate::mobile::storage::write(APP_FILE, &app_update(saved.as_deref(), section, open));
    }
    let _ = (section, open);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_values_round_trip_and_unknown_values_mean_never_toggled() {
        assert_eq!(
            storage_key("dashboard/cap-history/genshin"),
            "ahd-section:dashboard/cap-history/genshin"
        );
        for open in [true, false] {
            assert_eq!(parse_value(stored_value(open)), Some(open));
        }
        assert_eq!(parse_value("1"), None);
        assert_eq!(parse_value(""), None);
    }

    #[test]
    fn the_app_file_keeps_each_section_and_survives_a_broken_file() {
        assert_eq!(app_state(None, "a"), None);
        let one = app_update(None, "a", true);
        assert_eq!(app_state(Some(&one), "a"), Some(true));
        assert_eq!(app_state(Some(&one), "b"), None);
        let two = app_update(Some(&one), "b", false);
        assert_eq!(app_state(Some(&two), "a"), Some(true));
        assert_eq!(app_state(Some(&two), "b"), Some(false));
        let closed = app_update(Some(&two), "a", false);
        assert_eq!(app_state(Some(&closed), "a"), Some(false));
        assert_eq!(app_state(Some("not json"), "a"), None);
        assert_eq!(app_update(Some("not json"), "a", true), r#"{"a":true}"#);
        assert_eq!(APP_FILE, "sections.json");
    }
}
