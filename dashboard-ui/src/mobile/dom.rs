//! DOM work the browser build does through web-sys, done in the app's WebView through
//! `document::eval`. Scripts only receive internal IDs and fixed values, JSON-encoded.
use dioxus::{core::Task, prelude::*};
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Sets `lang`/`data-theme` and the theme-color meta. "system" follows the WebView's
/// color scheme, also when it changes later.
pub(crate) fn apply_preferences(language: &str, theme: &str) {
    let script = format!(
        r##"
        const root = document.documentElement;
        root.setAttribute("lang", {language});
        root.dataset.themeChoice = {theme};
        const media = matchMedia("(prefers-color-scheme: light)");
        const apply = () => {{
          const choice = root.dataset.themeChoice;
          const resolved = choice === "system" ? (media.matches ? "light" : "dark") : choice;
          root.setAttribute("data-theme", resolved);
          const meta = document.getElementById("theme-color");
          if (meta) meta.setAttribute("content", resolved === "light" ? "#F5F4F8" : "#0C0B0E");
        }};
        if (!window.__ahdThemeListener) {{
          window.__ahdThemeListener = apply;
          media.addEventListener("change", apply);
        }}
        apply();
        "##,
        language = quoted(language),
        theme = quoted(theme),
    );
    let _ = document::eval(&script);
}

pub(crate) fn focus(id: &str) {
    let _ = document::eval(&format!(
        "const e = document.getElementById({}); if (e && e.focus) e.focus();",
        quoted(id)
    ));
}

/// Saves the currently focused element before the busy fieldset disables it.
pub(crate) fn remember_active_focus(token: u64) {
    let _ = document::eval(&format!(
        "window.__ahdActionFocus = window.__ahdActionFocus || {{}}; \
         const el = document.activeElement; \
         window.__ahdActionFocus[{token}] = (el && el !== document.body && el !== document.documentElement) ? el : null;"
    ));
}

/// Restores lost focus to the error banner or the saved trigger once the busy shell unlocks.
pub(crate) fn settle_focus(token: u64, status_id: &str, new_error: bool) {
    let _ = document::eval(&format!(
        r#"(async () => {{
          const map = window.__ahdActionFocus;
          const trigger = map ? map[{token}] : null;
          if (map) delete map[{token}];
          const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
          for (let i = 0; i < 10; i++) {{
            await wait(30);
            if (!trigger || !trigger.isConnected || !trigger.matches(':disabled')) break;
          }}
          const isLost = () => {{
            const active = document.activeElement;
            return !active || active === document.body || active === document.documentElement;
          }};
          const tryFocus = (el) => {{
            if (!el || !el.isConnected) return false;
            try {{
              if (el.matches(':disabled')) return false;
              el.focus();
              return !isLost();
            }} catch (_) {{
              return false;
            }}
          }};
          if (isLost()) {{
            if ({new_error}) {{
              const status = document.getElementById({status_id});
              if (!tryFocus(status)) tryFocus(trigger);
            }} else {{
              tryFocus(trigger);
            }}
          }}
        }})().catch(() => {{}});"#,
        status_id = quoted(status_id),
    ));
}

/// Remasks a revealed password input on window blur, backgrounding, or focus leaving the control.
pub(crate) struct PasswordMask {
    id: u64,
    task: Task,
}

impl PasswordMask {
    pub(crate) fn attach(control_id: &str, on_mask: EventHandler<()>) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let script = format!(
            r#"
            const key = {id};
            const controlId = {control_id};
            const mask = () => {{ try {{ dioxus.send(true); }} catch (_) {{}} }};
            const onFocusOut = (event) => {{
              const input = document.getElementById(controlId);
              const control = input && input.parentElement;
              if (control && control.contains(event.target) && !control.contains(event.relatedTarget)) mask();
            }};
            window.addEventListener("blur", mask);
            document.addEventListener("visibilitychange", mask);
            document.addEventListener("focusout", onFocusOut);
            window.__ahdPasswordMasks = window.__ahdPasswordMasks || {{}};
            window.__ahdPasswordMasks[key] = () => {{
              window.removeEventListener("blur", mask);
              document.removeEventListener("visibilitychange", mask);
              document.removeEventListener("focusout", onFocusOut);
            }};
            "#,
            control_id = quoted(control_id),
        );
        let mut eval = document::eval(&script);
        let task = spawn(async move {
            while eval.recv::<bool>().await.is_ok() {
                on_mask.call(());
            }
        });
        Self { id, task }
    }
}

impl Drop for PasswordMask {
    fn drop(&mut self) {
        self.task.cancel();
        let _ = document::eval(&format!(
            "const remove = window.__ahdPasswordMasks && window.__ahdPasswordMasks[{id}]; \
             if (remove) {{ delete window.__ahdPasswordMasks[{id}]; remove(); }}",
            id = self.id
        ));
    }
}

/// Scrolls the parent of `id` sideways just enough to show it (scrolling tab bars).
pub(crate) fn reveal_horizontally(id: &str) {
    let _ = document::eval(&format!(
        "const e = document.getElementById({}); const p = e && e.parentElement; \
         if (p) {{ const r = e.getBoundingClientRect(), b = p.getBoundingClientRect(); \
         if (r.left < b.left) p.scrollLeft -= b.left - r.left; \
         else if (r.right > b.right) p.scrollLeft += r.right - b.right; }}",
        quoted(id)
    ));
}

pub(crate) fn set_checked(id: &str, checked: bool) {
    let _ = document::eval(&format!(
        "const e = document.getElementById({}); if (e) e.checked = {checked};",
        quoted(id)
    ));
}

/// Writes a stored value back into a `select` (see `pages::common::reset_value`).
pub(crate) fn set_value(id: &str, value: &str) {
    let _ = document::eval(&format!(
        "const e = document.getElementById({}); if (e) e.value = {};",
        quoted(id),
        quoted(value)
    ));
}

/// Shifts a just-opened popover sideways (CSSOM `translate`, allowed under the CSP) so it
/// stays inside the WebView with an 8px margin (see `pages::disclosure::keep_in_view`).
pub(crate) fn keep_in_view(id: &str) {
    let _ = document::eval(&format!(
        "const e = document.getElementById({}); if (e) {{ e.style.removeProperty('translate'); \
         const r = e.getBoundingClientRect(), w = document.documentElement.clientWidth; \
         let dx = 0; if (r.right > w - 8) dx = w - 8 - r.right; if (r.left + dx < 8) dx = 8 - r.left; \
         if (dx) e.style.setProperty('translate', dx + 'px 0'); }}",
        quoted(id)
    ));
}

/// An open native `<dialog>`: Escape, backdrop clicks, `close` and (while `back_closes`)
/// Android's Back key report through `onclose`; dropping it closes the dialog and restores
/// scroll and focus.
pub(crate) struct Modal {
    id: String,
    task: Task,
    back: u64,
}

impl Modal {
    pub(crate) fn open(id: &str, back_closes: bool, onclose: EventHandler<()>) -> Self {
        let script = format!(
            r#"
            const id = {id};
            const d = document.getElementById(id);
            if (!d) return;
            const previous = document.activeElement;
            try {{ if (!d.open) d.showModal(); }} catch (_) {{ return; }}
            const root = document.documentElement, body = document.body;
            const saved = [root.style.overflow, body.style.overflow];
            root.style.overflow = "hidden";
            body.style.overflow = "hidden";
            const onCancel = (e) => {{ e.preventDefault(); dioxus.send(true); }};
            const onClose = () => dioxus.send(true);
            const onClick = (e) => {{
              if (e.target !== d) return;
              const r = d.getBoundingClientRect();
              if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) dioxus.send(true);
            }};
            d.addEventListener("cancel", onCancel);
            d.addEventListener("close", onClose);
            d.addEventListener("click", onClick);
            window.__ahdModals = window.__ahdModals || {{}};
            window.__ahdModals[id] = () => {{
              d.removeEventListener("cancel", onCancel);
              d.removeEventListener("close", onClose);
              d.removeEventListener("click", onClick);
              if (d.open) d.close();
              root.style.overflow = saved[0];
              body.style.overflow = saved[1];
              if (previous && previous.isConnected && previous.focus) previous.focus();
            }};
            "#,
            id = quoted(id)
        );
        let mut eval = document::eval(&script);
        let task = spawn(async move {
            while eval.recv::<bool>().await.is_ok() {
                onclose.call(());
            }
        });
        Self {
            id: id.to_owned(),
            task,
            back: super::back::register(back_closes, onclose),
        }
    }

    pub(crate) fn set_back_closes(&self, back_closes: bool) {
        super::back::set_closes(self.back, back_closes);
    }
}

impl Drop for Modal {
    fn drop(&mut self) {
        super::back::unregister(self.back);
        self.task.cancel();
        let _ = document::eval(&format!(
            "const id = {}; const close = window.__ahdModals && window.__ahdModals[id]; \
             if (close) {{ delete window.__ahdModals[id]; close(); }}",
            quoted(&self.id)
        ));
    }
}

/// The Geetest widget of the HoYoverse login (`assets/hoyoverse-captcha.js`, the same file
/// the browser build loads): started with the server's challenge (JSON-encoded by
/// `app::captcha`), its events come back through `dioxus.send`. Dropping it removes the
/// widget.
pub(crate) struct Captcha {
    task: Task,
    token: u64,
}

const CAPTCHA_SCRIPT: &str = include_str!("../../assets/hoyoverse-captcha.js");

impl Captcha {
    pub(crate) fn start(
        token: u64,
        spec: &str,
        mut on_event: impl FnMut(serde_json::Value) + 'static,
    ) -> Self {
        let script = format!(
            "{CAPTCHA_SCRIPT}\nwindow.__ahdCaptchaSinks = window.__ahdCaptchaSinks || {{}};\nwindow.__ahdCaptchaSinks[{token}] = (detail) => dioxus.send(detail);\nwindow.ahdCaptcha.start({spec});"
        );
        let mut eval = document::eval(&script);
        let task = spawn(async move {
            while let Ok(event) = eval.recv::<serde_json::Value>().await {
                on_event(event);
            }
        });
        Self { task, token }
    }

    pub(crate) fn open() {
        let _ = document::eval("window.ahdCaptcha && window.ahdCaptcha.open();");
    }

    pub(crate) fn close() {
        let _ = document::eval("window.ahdCaptcha && window.ahdCaptcha.close();");
    }
}

impl Drop for Captcha {
    fn drop(&mut self) {
        self.task.cancel();
        let token = self.token;
        let _ = document::eval(&format!(
            "if (window.__ahdCaptchaSinks) {{ delete window.__ahdCaptchaSinks[{token}]; }} window.ahdCaptcha && window.ahdCaptcha.stop({token});"
        ));
    }
}

/// Pull-to-refresh on the page's top edge: a single-finger drag down while the page
/// is scrolled to the top moves `#pull-refresh` (CSS variables `--pull`/`--pull-turn`,
/// `data-pulling`/`data-armed`), and releasing past the threshold calls `on_pull`.
/// Open dialogs, touches on form controls and mostly horizontal swipes never pull, and a
/// tab pager drag (`.swipe-tabs[data-swipe-drag]`, `mobile::swipe`) cancels a pull.
/// Dropping it removes the listeners. Each instance keeps its own listeners (the dashboard
/// and the events page both pull): the next page mounts before the previous one is
/// dropped, so a shared handle would let the old page remove the new page's listeners.
pub(crate) struct PullToRefresh {
    task: Task,
    id: u64,
}

const PULL_SCRIPT: &str = r#"
const ID = __AHD_PULL_ID__;
const THRESHOLD = 72, MAX = 112;
const root = () => document.scrollingElement || document.documentElement;
const indicator = () => document.getElementById("pull-refresh");
let startX = 0, startY = null, pull = 0, active = false;
const reset = () => {
  const e = indicator();
  if (!e) return;
  e.style.removeProperty("--pull");
  e.style.removeProperty("--pull-turn");
  delete e.dataset.pulling;
  delete e.dataset.armed;
};
const start = (ev) => {
  startY = null; active = false; pull = 0;
  if (ev.touches.length !== 1 || (window.visualViewport && window.visualViewport.scale > 1.01) || root().scrollTop > 0 || document.querySelector("dialog[open]")) return;
  const t = ev.target;
  if (t && t.closest && t.closest("input,select,textarea")) return;
  startX = ev.touches[0].clientX; startY = ev.touches[0].clientY;
};
const move = (ev) => {
  if (startY === null || ev.touches.length !== 1) return;
  // A tab pager drag (mobile/swipe.rs) owns this touch: drop the pull.
  if (document.querySelector(".swipe-tabs[data-swipe-drag]")) { startY = null; active = false; pull = 0; reset(); return; }
  const dx = ev.touches[0].clientX - startX, dy = ev.touches[0].clientY - startY;
  if (!active) {
    if (dy < -8 || Math.abs(dx) > Math.abs(dy) + 4) { startY = null; return; }
    if (dy < 12 || root().scrollTop > 0) return;
    active = true;
  }
  pull = Math.min(MAX, Math.max(0, (dy - 12) * 0.5));
  const e = indicator();
  if (!e) return;
  e.dataset.pulling = "";
  e.style.setProperty("--pull", pull + "px");
  e.style.setProperty("--pull-turn", (pull * 3) + "deg");
  if (pull >= THRESHOLD) e.dataset.armed = ""; else delete e.dataset.armed;
};
const end = (ev) => {
  const fire = active && pull >= THRESHOLD && ev.type === "touchend";
  startY = null; active = false; pull = 0;
  reset();
  if (fire) dioxus.send(true);
};
const listeners = [["touchstart", start], ["touchmove", move], ["touchend", end], ["touchcancel", end]];
for (const [type, fn] of listeners) window.addEventListener(type, fn, { passive: true });
window.__ahdPulls = window.__ahdPulls || {};
window.__ahdPulls[ID] = () => {
  for (const [type, fn] of listeners) window.removeEventListener(type, fn);
  reset();
};
"#;

impl PullToRefresh {
    pub(crate) fn attach(mut on_pull: impl FnMut() + 'static) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut eval = document::eval(&pull_script(id));
        let task = spawn(async move {
            while eval.recv::<bool>().await.is_ok() {
                on_pull();
            }
        });
        Self { task, id }
    }
}

fn pull_script(id: u64) -> String {
    PULL_SCRIPT.replace("__AHD_PULL_ID__", &id.to_string())
}

impl Drop for PullToRefresh {
    fn drop(&mut self) {
        self.task.cancel();
        let _ = document::eval(&format!(
            "const remove = window.__ahdPulls && window.__ahdPulls[{id}]; \
             if (remove) {{ delete window.__ahdPulls[{id}]; remove(); }}",
            id = self.id
        ));
    }
}

/// Whether a media query matches, kept current while the component is mounted.
pub(crate) fn use_media_query(query: &'static str) -> Signal<bool> {
    let mut matches = use_signal(|| false);
    use_hook(move || {
        let mut eval = document::eval(&format!(
            "const m = matchMedia({}); dioxus.send(m.matches); \
             m.addEventListener('change', (e) => dioxus.send(e.matches));",
            quoted(query)
        ));
        spawn(async move {
            while let Ok(value) = eval.recv::<bool>().await {
                matches.set(value);
            }
        });
    });
    matches
}

static HIDDEN: AtomicBool = AtomicBool::new(false);

/// Whether the WebView reports the page hidden (app in the background).
pub(crate) fn hidden() -> bool {
    HIDDEN.load(Ordering::Relaxed)
}

/// Tracks `document.hidden` and calls `on_visible` when the app returns to the foreground.
pub(crate) fn use_visibility(mut on_visible: impl FnMut() + 'static) {
    use_hook(move || {
        let mut eval = document::eval(
            "document.addEventListener('visibilitychange', () => dioxus.send(document.hidden)); \
             dioxus.send(document.hidden);",
        );
        spawn(async move {
            while let Ok(hidden) = eval.recv::<bool>().await {
                let was_hidden = HIDDEN.swap(hidden, Ordering::Relaxed);
                if was_hidden && !hidden {
                    on_visible();
                }
            }
        });
    });
}

/// In-WebView history so the Android back button returns to the previous page.
pub(crate) fn write_path(path: &str, replace: bool) {
    let method = if replace { "replaceState" } else { "pushState" };
    let _ = document::eval(&format!(
        "const p = {}; if (location.pathname !== p || location.hash) history.{method}(null, '', p);",
        quoted(path)
    ));
}

/// Calls `on_pop` with the new path after back/forward.
pub(crate) fn use_popstate(mut on_pop: impl FnMut(String) + 'static) {
    use_hook(move || {
        let mut eval = document::eval(
            "window.addEventListener('popstate', () => dioxus.send(location.pathname));",
        );
        spawn(async move {
            while let Ok(path) = eval.recv::<String>().await {
                on_pop(path);
            }
        });
    });
}
