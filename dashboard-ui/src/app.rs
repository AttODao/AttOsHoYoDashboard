mod actions;
mod browser_login;
mod captcha;
mod codes;
mod credentials;
mod data;
#[cfg(feature = "mobile")]
mod device_notifications;
mod display;
#[cfg(feature = "mobile")]
mod home_widgets;
mod hoyoverse_login;
mod navigation;
mod preferences;
mod sections;
mod server;
mod session;
mod settings_file;
mod state;
pub(crate) mod swipe;
#[cfg(feature = "mobile")]
mod updates;

#[path = "pages/mod.rs"]
mod pages;

use data::load_dashboard_data;
use dioxus::prelude::*;
use pages::{
    app_login::AppLoginPage,
    app_nav::AppHead,
    auth::{LoadingPage, LoginPage, OnboardingPage},
    docs::DocsPage,
    shell::Shell,
};
use session::{bootstrap, refresh_me};
use state::{AppState, Page, Phase, current_ready_page, initial_page};

// External CSS uses these fingerprinted filenames; retain them without a second DX suffix.
#[used]
static FONT_JP: Asset = asset!(
    "/assets/fonts/noto-sans-jp-d822cd8f9495.woff2",
    AssetOptions::builder().with_hash_suffix(false)
);
#[used]
static FONT_DISPLAY: Asset = asset!(
    "/assets/fonts/orbitron-4354932df8f5.woff2",
    AssetOptions::builder().with_hash_suffix(false)
);

// The web manifest names this icon by a fixed path.
#[used]
static APP_ICON: Asset = asset!(
    "/assets/dashboard-icon.png",
    AssetOptions::builder().with_hash_suffix(false)
);

#[component]
pub fn App() -> Element {
    let preferences = use_context_provider(|| Signal::new(preferences::Preferences::load()));
    use_effect(move || preferences.read().apply());
    #[cfg(feature = "mobile")]
    preferences::use_device_language(preferences);
    #[cfg(target_arch = "wasm32")]
    let _system_theme = use_hook(move || browser::on_system_theme_change(preferences));
    let state = use_signal(|| AppState::new(initial_page()));
    let app_login = use_signal(navigation::app_login_request);
    navigation::use_browser_history(state);
    #[cfg(feature = "mobile")]
    crate::mobile::back::use_back_key();
    #[cfg(feature = "mobile")]
    device_notifications::use_device_notifications(state);
    #[cfg(feature = "mobile")]
    home_widgets::use_home_widgets(state);
    #[cfg(feature = "mobile")]
    browser_login::use_browser_login(state);
    #[cfg(feature = "mobile")]
    let updates = updates::use_update_check();
    #[cfg(feature = "mobile")]
    let update_dialog = rsx! { pages::app_update::UpdateDialog { updates } };
    #[cfg(not(feature = "mobile"))]
    let update_dialog = rsx! {};
    use_effect(move || {
        let read = state.read();
        let title = page_title(read.page, read.phase, read.ready(), *preferences.read());
        drop(read);
        browser::set_title(&title);
    });

    use_future(move || async move {
        bootstrap(state).await;
    });

    // Refresh the dashboard every minute while it is on screen, and at once when
    // the tab becomes visible again; a hidden tab makes no requests.
    let mut last_refresh = use_signal(|| 0.0_f64);
    let refresh = move || async move {
        let snapshot = state.read().clone();
        if snapshot.busy
            || snapshot.phase != Phase::SignedIn
            || snapshot.page != Page::Dashboard
            || browser::hidden()
        {
            return;
        }
        last_refresh.set(browser::now_ms());
        if refresh_me(state).await && current_ready_page(state, Page::Dashboard) {
            load_dashboard_data(state, false).await;
        }
    };
    use_future(move || async move {
        loop {
            crate::platform::sleep_ms(60_000).await;
            refresh().await;
        }
    });
    #[cfg(target_arch = "wasm32")]
    let _visible = use_hook(move || {
        browser::on_visible(move || {
            if browser::now_ms() - *last_refresh.peek() >= 60_000.0 {
                spawn(async move { refresh().await });
            }
        })
    });
    #[cfg(feature = "mobile")]
    crate::mobile::dom::use_visibility(move || {
        if browser::now_ms() - *last_refresh.peek() >= 60_000.0 {
            spawn(async move { refresh().await });
        }
    });

    let owner_key = state
        .read()
        .me
        .as_ref()
        .map(|me| me.id.to_string())
        .unwrap_or_default();
    rsx! {
        document::Link { rel: "icon", r#type: "image/png", sizes: "32x32", href: asset!("/assets/favicon.png") }
        document::Link { rel: "apple-touch-icon", href: APP_ICON }
        document::Link { rel: "manifest", href: "/manifest.webmanifest" }
        document::Meta { id: "theme-color", name: "theme-color", content: "#0C0B0E" }
        document::Link { rel: "license", href: asset!("/assets/fonts/noto-sans-jp-OFL.txt") }
        document::Link { rel: "license", href: asset!("/assets/fonts/orbitron-OFL.txt") }
        document::Stylesheet { href: asset!("/assets/dx-components-theme.css") }
        document::Stylesheet { href: asset!("/assets/dashboard.css") }
        AppHead {}
        document::Link { rel: "license", href: asset!("/src/components/LICENSE-MIT") }
        fieldset { class: "app-shell", disabled: state.read().busy, "aria-busy": state.read().busy, "aria-label": preferences.read().text("app.dashboard_actions"),
            if state.read().page == Page::Docs && !crate::platform::APP {
                DocsPage { state }
            } else {
                match state.read().phase {
                    Phase::Unchecked | Phase::Loading => rsx! { LoadingPage {} },
                    Phase::SignedOut => rsx! { LoginPage { state, app_login: app_login.read().is_some() } },
                    Phase::SignedIn => rsx! {
                        if app_login.read().is_some() {
                            AppLoginPage { key: "{owner_key}", state, request: app_login }
                        } else if !state.read().ready() {
                            OnboardingPage { key: "{owner_key}", state }
                        } else {
                            Shell { key: "{owner_key}", state }
                        }
                    },
                }
            }
        }
        {update_dialog}
    }
}

/// Browser tab title: the current page, then the product name.
fn page_title(page: Page, phase: Phase, ready: bool, ui: preferences::Preferences) -> String {
    let app = ui.text("app.title");
    let key = match (phase, page) {
        (_, Page::Docs) => Some("docs.title"),
        (Phase::SignedOut, _) => Some("auth.sign_in"),
        (Phase::SignedIn, _) if !ready => Some("auth.setup"),
        // Exhaustive, so a new page cannot ship with the bare product name as its title.
        (Phase::SignedIn, page) => Some(match page {
            Page::Dashboard => "dashboard.dashboard",
            Page::Events => "calendar.page_title",
            Page::Uids => "settings.uids",
            Page::Rewards => "settings.bonus",
            Page::Codes => "settings.codes",
            Page::Link => "settings.link",
            Page::Security => "settings.security",
            Page::Notifications => "settings.notifications",
            Page::Transfer => "settings.transfer",
            Page::Delete => "settings.delete",
            Page::Admin => "admin.admin_settings",
            Page::About => "about.title",
            // Handled by the first arm; listed to keep the match exhaustive.
            Page::Docs => "docs.title",
        }),
        _ => None,
    };
    match key {
        Some(key) => format!("{} – {app}", ui.text(key)),
        None => app.to_owned(),
    }
}

/// Small browser hooks; native tests see inert stand-ins.
mod browser {
    pub(super) fn set_title(title: &str) {
        #[cfg(target_arch = "wasm32")]
        if let Some(document) = web_sys::window().and_then(|w| w.document()) {
            document.set_title(title);
        }
        let _ = title;
    }

    pub(super) fn hidden() -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            web_sys::window()
                .and_then(|w| w.document())
                .is_some_and(|d| d.hidden())
        }
        #[cfg(feature = "mobile")]
        {
            crate::mobile::dom::hidden()
        }
        #[cfg(not(any(target_arch = "wasm32", feature = "mobile")))]
        false
    }

    pub(super) fn now_ms() -> f64 {
        crate::platform::now_ms()
    }

    /// Keeps a browser listener for the lifetime of the owning hook.
    #[cfg(target_arch = "wasm32")]
    pub(super) struct Listener {
        target: web_sys::EventTarget,
        event: &'static str,
        callback: wasm_bindgen::closure::Closure<dyn FnMut(web_sys::Event)>,
    }

    #[cfg(target_arch = "wasm32")]
    impl Drop for Listener {
        fn drop(&mut self) {
            use wasm_bindgen::JsCast;
            let _ = self.target.remove_event_listener_with_callback(
                self.event,
                self.callback.as_ref().unchecked_ref(),
            );
        }
    }

    /// Adds a browser listener whose handler runs like a Dioxus event handler. A raw web-sys
    /// closure runs outside every component scope, where `spawn` (and every other API that
    /// needs the current scope) panics and aborts the whole Wasm UI: the page stays drawn but
    /// no control responds any more. Wrapping the handler in a `Callback` created by the
    /// owning hook puts that component's scope back on the stack for each event, so call
    /// this (and `on_visible`/`on_system_theme_change`) from a hook initializer.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn listen(
        target: web_sys::EventTarget,
        event: &'static str,
        handler: impl FnMut(web_sys::Event) + 'static,
    ) -> Option<std::rc::Rc<Listener>> {
        use wasm_bindgen::JsCast;
        let handler = dioxus::prelude::Callback::new(handler);
        let callback = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::Event)>::new(
            move |event: web_sys::Event| handler.call(event),
        );
        target
            .add_event_listener_with_callback(event, callback.as_ref().unchecked_ref())
            .ok()?;
        Some(std::rc::Rc::new(Listener {
            target,
            event,
            callback,
        }))
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn on_visible(mut handler: impl FnMut() + 'static) -> Option<std::rc::Rc<Listener>> {
        let document = web_sys::window()?.document()?;
        let watched = document.clone();
        listen(document.into(), "visibilitychange", move |_| {
            if !watched.hidden() {
                handler();
            }
        })
    }

    /// Re-applies a "system" theme when the browser's color scheme changes.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn on_system_theme_change(
        preferences: dioxus::prelude::Signal<super::preferences::Preferences>,
    ) -> Option<std::rc::Rc<Listener>> {
        use dioxus::prelude::*;
        let media = web_sys::window()?
            .match_media("(prefers-color-scheme: light)")
            .ok()??;
        listen(media.into(), "change", move |_| preferences.peek().apply())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_titles_name_the_page_then_the_product() {
        let ui = preferences::Preferences::default();
        assert_eq!(
            page_title(Page::About, Phase::SignedIn, true, ui),
            "このアプリについて – AHD"
        );
        assert_eq!(
            page_title(Page::Dashboard, Phase::SignedIn, true, ui),
            "ダッシュボード – AHD"
        );
        assert_eq!(
            page_title(Page::Admin, Phase::SignedOut, false, ui),
            "ログイン – AHD"
        );
        assert_eq!(
            page_title(Page::Rewards, Phase::SignedIn, false, ui),
            "初期設定 – AHD"
        );
        assert_eq!(
            page_title(Page::Docs, Phase::Unchecked, false, ui),
            "APIドキュメント – AHD"
        );
        assert_eq!(
            page_title(Page::Dashboard, Phase::Loading, false, ui),
            "AHD"
        );
        assert_eq!(
            page_title(Page::Notifications, Phase::SignedIn, true, ui),
            "通知 – AHD"
        );
        assert_eq!(
            page_title(Page::Events, Phase::SignedIn, true, ui),
            "イベント – AHD"
        );
        assert_eq!(
            page_title(Page::Codes, Phase::SignedIn, true, ui),
            "交換コード – AHD"
        );
    }
}
