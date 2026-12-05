use super::actions::spawn_root;
use super::data::load_page_data;
use crate::models::{
    AdminCodes, ApiTokenView, AuditEntry, CodeCatalogue, CodeHistoryEntry, CodeRedemption,
    CodeSetting, CookieStatus, GameAccount, GameCalendar, GameChallenges, GameStatus, MeView,
    NotificationChannelView, PasskeyView, PersonalNotificationView, ResourceHistory, RewardRun,
    RewardSetting, ServerSettings, SessionView, UserView,
};
use dioxus::prelude::*;
use std::collections::BTreeMap;
use uuid::Uuid;

pub(super) const DASHBOARD_GAMES: [&str; 2] = ["genshin", "starrail"];

#[derive(Clone, Default, PartialEq)]
pub(super) struct GameSelection {
    pub(super) id: Option<Uuid>,
    pub(super) request: u64,
    pub(super) generation: u64,
    pub(super) loading: bool,
    /// Message key of the last refresh problem for this selection.
    pub(super) error: Option<&'static str>,
    /// The endgame summary has its own request guard, loading flag and problem key.
    pub(super) challenge_request: u64,
    pub(super) challenges_loading: bool,
    pub(super) challenges_error: Option<&'static str>,
    /// The server has no summary for this UID (404, e.g. a server older than the
    /// endpoint, which an app release may talk to): the section stays hidden.
    pub(super) challenges_unavailable: bool,
    /// The event calendar likewise (a server older than the endpoint answers 404).
    pub(super) calendar_request: u64,
    pub(super) calendar_loading: bool,
    pub(super) calendar_error: Option<&'static str>,
    pub(super) calendar_unavailable: bool,
    /// The time-at-cap history likewise (a 404 drops it); a refresh failure keeps the
    /// last one.
    pub(super) history_request: u64,
    pub(super) history_loading: bool,
    pub(super) history_error: Option<&'static str>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Dashboard,
    /// Running and announced events and banners (not tied to a UID), as a timeline.
    Events,
    Link,
    Uids,
    Rewards,
    /// Redemption codes: per-UID modes, code entry and the redemption history.
    Codes,
    Security,
    Notifications,
    Transfer,
    Admin,
    Delete,
    Docs,
    About,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    /// Public docs entry: /me has not been consulted, so leaving Docs must bootstrap.
    Unchecked,
    Loading,
    SignedOut,
    SignedIn,
}

#[derive(Clone, PartialEq)]
pub(super) struct StatusLine {
    pub(super) message_key: &'static str,
    pub(super) kind: &'static str,
    /// Distinguishes repeated messages, so a timer only clears the line it showed.
    pub(super) serial: u64,
}

/// How long a success or info line stays before clearing itself.
const STATUS_DISMISS_MS: u32 = 8_000;

/// The shown status line's element ID; a failed action moves focus there.
pub(super) const STATUS_ID: &str = "status-message";

/// Manual reward runs being followed after their 202s; see `data::start_reward_poll`.
#[derive(Clone, PartialEq)]
pub(super) struct RewardPoll {
    pub(super) token: u64,
    pub(super) settings: Vec<Uuid>,
    /// Following stops when the user leaves this page.
    pub(super) page: Page,
}

#[derive(Clone, PartialEq)]
pub(super) struct AccountStatusEntry {
    pub(super) id: Uuid,
    pub(super) status: GameStatus,
}

#[derive(Clone, PartialEq)]
pub(super) struct AccountChallengesEntry {
    pub(super) id: Uuid,
    pub(super) challenges: GameChallenges,
}

#[derive(Clone, PartialEq)]
pub(super) struct AccountCalendarEntry {
    pub(super) id: Uuid,
    pub(super) calendar: GameCalendar,
}

#[derive(Clone, PartialEq)]
pub(super) struct AccountHistoryEntry {
    pub(super) id: Uuid,
    pub(super) history: ResourceHistory,
}

#[derive(Clone, PartialEq)]
pub(super) struct AppState {
    pub(super) phase: Phase,
    /// Session epoch: changes on bootstrap, sign-out and owner change only.
    pub(super) generation: u64,
    /// Token of the action holding `busy`; see `actions::spawn_action`.
    pub(super) action: u64,
    pub(super) page: Page,
    pub(super) me: Option<MeView>,
    pub(super) status: Option<StatusLine>,
    pub(super) busy: bool,
    pub(super) logout_unconfirmed: bool,
    pub(super) hoyolab: Option<CookieStatus>,
    pub(super) hoyolab_error: Option<String>,
    /// A HoYoverse login asked for on another page (Codes tab, dashboard): the HoYoLAB
    /// link tab starts it when it opens.
    pub(super) hoyoverse_login_requested: bool,
    /// `None` until the first reply: lists distinguish "loading" from "empty".
    pub(super) accounts: Option<Vec<GameAccount>>,
    pub(super) accounts_error: Option<String>,
    pub(super) selected_accounts: BTreeMap<&'static str, GameSelection>,
    /// The game tab of the dashboard and the events page (one panel at a time on narrow
    /// screens); a home-screen widget tap selects its game.
    pub(super) dashboard_game: &'static str,
    pub(super) account_statuses: Vec<AccountStatusEntry>,
    pub(super) account_challenges: Vec<AccountChallengesEntry>,
    pub(super) account_calendars: Vec<AccountCalendarEntry>,
    pub(super) account_histories: Vec<AccountHistoryEntry>,
    pub(super) rewards: Vec<RewardSetting>,
    pub(super) rewards_error: Option<String>,
    pub(super) reward_runs: Option<Vec<RewardRun>>,
    pub(super) reward_runs_error: Option<String>,
    pub(super) reward_poll: Option<RewardPoll>,
    /// Redemption codes (the Codes tab; the dashboard hint reads the history and the
    /// redemption state). `None` until loaded.
    pub(super) code_settings: Option<Vec<CodeSetting>>,
    pub(super) code_catalogue: Option<CodeCatalogue>,
    pub(super) code_history: Option<Vec<CodeHistoryEntry>>,
    pub(super) code_redemption: Option<CodeRedemption>,
    /// Message key of the failed Codes tab load.
    pub(super) codes_error: Option<String>,
    /// The Codes tab needs a verified HoYoLAB link first.
    pub(super) codes_unlinked: bool,
    pub(super) admin_codes: Option<AdminCodes>,
    pub(super) admin_codes_error: Option<String>,
    pub(super) passkeys: Option<Vec<PasskeyView>>,
    pub(super) passkeys_error: Option<String>,
    pub(super) sessions: Option<Vec<SessionView>>,
    pub(super) sessions_error: Option<String>,
    pub(super) api_tokens: Option<Vec<ApiTokenView>>,
    pub(super) api_tokens_error: Option<String>,
    pub(super) notifications: Option<PersonalNotificationView>,
    pub(super) notifications_error: Option<String>,
    pub(super) admin_notifications: Option<NotificationChannelView>,
    pub(super) admin_notifications_error: Option<String>,
    pub(super) server: Option<ServerSettings>,
    pub(super) admin_users: Option<Vec<UserView>>,
    pub(super) admin_error: Option<String>,
    pub(super) admin_audit: Option<Vec<AuditEntry>>,
    pub(super) admin_audit_error: Option<String>,
    /// Whether an older audit page may exist.
    pub(super) admin_audit_more: bool,
    pub(super) openapi: Option<serde_json::Value>,
    pub(super) openapi_error: Option<String>,
}

impl AppState {
    pub(super) fn new(page: Page) -> Self {
        Self {
            phase: Phase::Loading,
            generation: 0,
            action: 0,
            page,
            me: None,
            status: None,
            busy: false,
            logout_unconfirmed: false,
            hoyolab: None,
            hoyolab_error: None,
            hoyoverse_login_requested: false,
            accounts: None,
            accounts_error: None,
            selected_accounts: BTreeMap::new(),
            dashboard_game: DASHBOARD_GAMES[0],
            account_statuses: Vec::new(),
            account_challenges: Vec::new(),
            account_calendars: Vec::new(),
            account_histories: Vec::new(),
            rewards: Vec::new(),
            rewards_error: None,
            reward_runs: None,
            reward_runs_error: None,
            reward_poll: None,
            code_settings: None,
            code_catalogue: None,
            code_history: None,
            code_redemption: None,
            codes_error: None,
            codes_unlinked: false,
            admin_codes: None,
            admin_codes_error: None,
            passkeys: None,
            passkeys_error: None,
            sessions: None,
            sessions_error: None,
            api_tokens: None,
            api_tokens_error: None,
            notifications: None,
            notifications_error: None,
            admin_notifications: None,
            admin_notifications_error: None,
            server: None,
            admin_users: None,
            admin_error: None,
            admin_audit: None,
            admin_audit_error: None,
            admin_audit_more: false,
            openapi: None,
            openapi_error: None,
        }
    }

    pub(super) fn ready(&self) -> bool {
        self.me.as_ref().is_some_and(|me| {
            !me.onboarding.password_change_required && me.onboarding.cookie_setup_complete
        })
    }

    pub(super) fn password_ok(&self) -> bool {
        self.me
            .as_ref()
            .is_some_and(|me| !me.onboarding.password_change_required)
    }

    pub(super) fn account_rows(&self) -> &[GameAccount] {
        self.accounts.as_deref().unwrap_or_default()
    }

    pub(super) fn visible_accounts(&self) -> Vec<GameAccount> {
        visible_detected_accounts(self.account_rows())
    }

    pub(super) fn selected_game_account(&self, game: &str) -> Option<Uuid> {
        let current = self
            .selected_accounts
            .get(game)
            .and_then(|selection| selection.id);
        select_game_account(current, self.account_rows(), game)
    }

    /// The games the dashboard and the events page show, and the one in front.
    pub(super) fn shown_games(&self) -> ShownGames {
        shown_games(self.accounts.as_deref(), self.dashboard_game)
    }

    pub(super) fn select_game_account(&mut self, game: &'static str, id: Option<Uuid>) {
        if !DASHBOARD_GAMES.contains(&game) {
            return;
        }
        let id = select_game_account(id, self.account_rows(), game);
        let selection = self.selected_accounts.entry(game).or_default();
        if selection.id != id {
            selection.id = id;
            selection.request = selection.request.saturating_add(1);
            selection.loading = false;
            selection.error = None;
            selection.challenge_request = selection.challenge_request.saturating_add(1);
            selection.challenges_loading = false;
            selection.challenges_error = None;
            selection.challenges_unavailable = false;
            selection.calendar_request = selection.calendar_request.saturating_add(1);
            selection.calendar_loading = false;
            selection.calendar_error = None;
            selection.calendar_unavailable = false;
            selection.history_request = selection.history_request.saturating_add(1);
            selection.history_loading = false;
            selection.history_error = None;
        }
    }

    pub(super) fn reconcile_dashboard_accounts(&mut self) {
        for game in DASHBOARD_GAMES {
            let id = self.selected_game_account(game);
            self.select_game_account(game, id);
        }
        let selected: Vec<_> = self
            .selected_accounts
            .values()
            .filter_map(|selection| selection.id)
            .collect();
        self.account_statuses
            .retain(|entry| selected.contains(&entry.id));
        self.account_challenges
            .retain(|entry| selected.contains(&entry.id));
        self.account_calendars
            .retain(|entry| selected.contains(&entry.id));
        self.account_histories
            .retain(|entry| selected.contains(&entry.id));
    }

    pub(super) fn clear_owner_data(&mut self) {
        self.hoyolab = None;
        self.hoyolab_error = None;
        self.hoyoverse_login_requested = false;
        self.accounts = None;
        self.accounts_error = None;
        self.selected_accounts.clear();
        self.account_statuses.clear();
        self.account_challenges.clear();
        self.account_calendars.clear();
        self.account_histories.clear();
        self.rewards.clear();
        self.rewards_error = None;
        self.reward_runs = None;
        self.reward_runs_error = None;
        self.reward_poll = None;
        self.code_settings = None;
        self.code_catalogue = None;
        self.code_history = None;
        self.code_redemption = None;
        self.codes_error = None;
        self.codes_unlinked = false;
        self.admin_codes = None;
        self.admin_codes_error = None;
        self.passkeys = None;
        self.passkeys_error = None;
        self.sessions = None;
        self.sessions_error = None;
        self.api_tokens = None;
        self.api_tokens_error = None;
        self.notifications = None;
        self.notifications_error = None;
        self.admin_notifications = None;
        self.admin_notifications_error = None;
        self.server = None;
        self.admin_users = None;
        self.admin_error = None;
        self.admin_audit = None;
        self.admin_audit_error = None;
        self.admin_audit_more = false;
    }
}

impl Page {
    /// The Android app leaves administration, the API docs, the settings file (it needs the
    /// browser's file picker and download) and account deletion to the web version; it never
    /// routes to them.
    pub(super) fn web_only(self) -> bool {
        matches!(
            self,
            Page::Admin | Page::Docs | Page::Transfer | Page::Delete
        )
    }
}

/// The page actually shown for a request: web-only pages fall back to the dashboard
/// in the app.
fn reachable(page: Page, app: bool) -> Page {
    if app && page.web_only() {
        Page::Dashboard
    } else {
        page
    }
}

pub(super) fn set_page(state: Signal<AppState>, page: Page) {
    if state.read().busy {
        return;
    }
    let page = reachable(page, crate::platform::APP);
    if state.read().phase != Phase::SignedOut || page == Page::Docs {
        super::navigation::push_page(page);
    }
    restore_page(state, page);
}

/// Opens the HoYoLAB link tab with the HoYoverse login started (the remedy of a refused
/// stoken, offered on the Codes tab and the dashboard).
pub(super) fn request_hoyoverse_login(mut state: Signal<AppState>) {
    set_page(state, Page::Link);
    if state.peek().page == Page::Link {
        state.write().hoyoverse_login_requested = true;
    }
}

pub(super) fn restore_page(mut state: Signal<AppState>, page: Page) {
    let page = reachable(page, crate::platform::APP);
    let page = if state.read().phase == Phase::SignedOut && page != Page::Docs {
        Page::Dashboard
    } else {
        page
    };
    if state.read().page == page {
        return;
    }
    let check_session = state.read().phase == Phase::Unchecked && page != Page::Docs;
    {
        let mut write = state.write();
        write.page = page;
        // A message belongs to the page it was raised on.
        write.status = None;
        if check_session {
            write.phase = Phase::Loading;
        }
    }
    spawn_root(async move {
        if check_session {
            super::session::bootstrap(state).await;
        } else {
            load_page_data(state, page).await;
        }
    });
}

pub(super) fn set_status(
    mut state: Signal<AppState>,
    message_key: &'static str,
    kind: &'static str,
) {
    static NEXT_STATUS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let serial = NEXT_STATUS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    state.write().status = Some(StatusLine {
        message_key,
        kind,
        serial,
    });
    // Errors need reading and a decision; they stay until dismissed or replaced.
    if kind != "error" {
        spawn_root(async move {
            crate::platform::sleep_ms(STATUS_DISMISS_MS).await;
            if state
                .read()
                .status
                .as_ref()
                .is_some_and(|status| status.serial == serial)
                && cfg!(any(target_arch = "wasm32", feature = "mobile"))
            {
                state.write().status = None;
            }
        });
    }
}

pub(super) fn clear_status(mut state: Signal<AppState>) {
    state.write().status = None;
}

pub(super) fn generation_matches(state: Signal<AppState>, generation: u64) -> bool {
    state.read().generation == generation
}

pub(super) fn upsert_status(mut state: Signal<AppState>, id: Uuid, status: GameStatus) {
    let mut write = state.write();
    if let Some(existing) = write
        .account_statuses
        .iter_mut()
        .find(|entry| entry.id == id)
    {
        existing.status = status;
    } else {
        write
            .account_statuses
            .push(AccountStatusEntry { id, status });
    }
}

pub(super) fn upsert_challenges(mut state: Signal<AppState>, id: Uuid, challenges: GameChallenges) {
    let mut write = state.write();
    if let Some(existing) = write
        .account_challenges
        .iter_mut()
        .find(|entry| entry.id == id)
    {
        existing.challenges = challenges;
    } else {
        write
            .account_challenges
            .push(AccountChallengesEntry { id, challenges });
    }
}

pub(super) fn upsert_calendar(mut state: Signal<AppState>, id: Uuid, calendar: GameCalendar) {
    let mut write = state.write();
    if let Some(existing) = write
        .account_calendars
        .iter_mut()
        .find(|entry| entry.id == id)
    {
        existing.calendar = calendar;
    } else {
        write
            .account_calendars
            .push(AccountCalendarEntry { id, calendar });
    }
}

pub(super) fn upsert_history(mut state: Signal<AppState>, id: Uuid, history: ResourceHistory) {
    let mut write = state.write();
    if let Some(existing) = write
        .account_histories
        .iter_mut()
        .find(|entry| entry.id == id)
    {
        existing.history = history;
    } else {
        write
            .account_histories
            .push(AccountHistoryEntry { id, history });
    }
}

pub(super) fn signed_in_generation(state: Signal<AppState>) -> Option<u64> {
    let read = state.read();
    (read.phase == Phase::SignedIn).then_some(read.generation)
}

pub(super) fn ready_generation(state: Signal<AppState>) -> Option<u64> {
    let read = state.read();
    (read.phase == Phase::SignedIn && read.ready()).then_some(read.generation)
}

pub(super) fn password_generation(state: Signal<AppState>) -> Option<u64> {
    let read = state.read();
    (read.phase == Phase::SignedIn && read.password_ok()).then_some(read.generation)
}

pub(super) fn current_generation(state: Signal<AppState>, generation: u64) -> bool {
    let read = state.read();
    read.generation == generation && read.phase == Phase::SignedIn
}

pub(super) fn current_ready_generation(state: Signal<AppState>, generation: u64) -> bool {
    let read = state.read();
    read.generation == generation && read.phase == Phase::SignedIn && read.ready()
}

pub(super) fn current_ready_page(state: Signal<AppState>, page: Page) -> bool {
    let read = state.read();
    read.phase == Phase::SignedIn && read.ready() && read.page == page
}

pub(super) fn current_ready_page_generation(
    state: Signal<AppState>,
    generation: u64,
    page: Page,
) -> bool {
    let read = state.read();
    read.generation == generation
        && read.phase == Phase::SignedIn
        && read.ready()
        && read.page == page
}

pub(super) fn select_game_account(
    current: Option<Uuid>,
    accounts: &[GameAccount],
    game: &str,
) -> Option<Uuid> {
    let mut eligible = accounts.iter().filter(|account| {
        account.game_kind == game
            && account.visible
            && account.detected
            && !account.game_uid.is_empty()
    });
    if current.is_some_and(|id| eligible.clone().any(|account| account.id == id)) {
        current
    } else {
        eligible.next().map(|account| account.id)
    }
}

/// The dashboard games the dashboard and the events page show (one panel each) and the
/// one in front (the selected tab on narrow screens).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ShownGames {
    /// The one game with a visible UID while the other has none. `None` shows every game
    /// with the game tabs: both games are in use, neither is (each panel then points to
    /// the UID settings), or the UID list has not loaded yet.
    only: Option<&'static str>,
    /// The game in front: the only shown game, otherwise the chosen tab.
    pub(super) active: &'static str,
}

impl ShownGames {
    /// The shown games in tab order.
    pub(super) fn games(self) -> Vec<&'static str> {
        match self.only {
            Some(game) => vec![game],
            None => DASHBOARD_GAMES.to_vec(),
        }
    }

    /// Whether the game tabs (and the swipe between panels) exist: more than one panel.
    pub(super) fn tabs(self) -> bool {
        self.only.is_none()
    }

    /// The pager position of `game` among the shown games; unknown games count as the first.
    pub(super) fn index(self, game: &str) -> usize {
        self.games()
            .iter()
            .position(|candidate| *candidate == game)
            .unwrap_or(0)
    }

    /// The game a tab change (a swipe) selects; nothing while a single game is shown.
    pub(super) fn tab_at(self, index: usize) -> Option<&'static str> {
        if self.tabs() {
            self.games().get(index).copied()
        } else {
            None
        }
    }
}

/// Which games to show. A game is in use when it has a visible UID (the same UIDs the
/// panels can select, `select_game_account`). While the UID list is unknown (loading, or
/// its first load failed) every game stays shown, so no panel disappears after the load.
/// `chosen` (`AppState::dashboard_game`, also set by widget taps) is kept as it is: with a
/// single game in use it only stops deciding the front panel, and it applies again once
/// both games are in use.
pub(super) fn shown_games(accounts: Option<&[GameAccount]>, chosen: &'static str) -> ShownGames {
    let only = accounts.and_then(|accounts| {
        let mut used = DASHBOARD_GAMES
            .into_iter()
            .filter(|game| select_game_account(None, accounts, game).is_some());
        match (used.next(), used.next()) {
            (Some(game), None) => Some(game),
            _ => None,
        }
    });
    ShownGames {
        only,
        active: only.unwrap_or(chosen),
    }
}

pub(super) fn visible_detected_accounts(accounts: &[GameAccount]) -> Vec<GameAccount> {
    accounts
        .iter()
        .filter(|account| account.visible && account.detected && !account.game_uid.is_empty())
        .cloned()
        .collect()
}

pub(super) fn initial_page() -> Page {
    reachable(super::navigation::initial_page(), crate::platform::APP)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Capabilities, Onboarding};

    fn uuid(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    #[test]
    fn the_app_never_routes_to_web_only_pages() {
        for page in [Page::Admin, Page::Docs, Page::Transfer, Page::Delete] {
            assert!(reachable(page, true) == Page::Dashboard);
            assert!(reachable(page, false) == page);
        }
        for page in [
            Page::Dashboard,
            Page::Events,
            Page::Uids,
            Page::Rewards,
            Page::Codes,
            Page::Link,
            Page::Security,
            Page::Notifications,
            Page::About,
        ] {
            assert!(reachable(page, true) == page);
        }
    }

    #[test]
    fn history_restoration_preserves_authenticated_deep_links_not_signed_out_routes() {
        fn check() -> Element {
            let mut state = use_signal(|| AppState::new(Page::Dashboard));
            state.write().phase = Phase::SignedOut;
            restore_page(state, Page::Security);
            assert!(state.read().page == Page::Dashboard);
            restore_page(state, Page::Docs);
            assert!(state.read().page == Page::Docs);
            restore_page(state, Page::Admin);
            assert!(state.read().page == Page::Dashboard);
            // Docs never consulted /me; leaving it checks the session, not the login gate.
            state.write().page = Page::Docs;
            state.write().phase = Phase::Unchecked;
            restore_page(state, Page::Security);
            assert!(state.read().page == Page::Security);
            assert!(state.read().phase == Phase::Loading);
            state.write().phase = Phase::Loading;
            state.write().busy = true;
            restore_page(state, Page::Security);
            assert!(state.read().page == Page::Security);
            state.write().phase = Phase::SignedIn;
            restore_page(state, Page::Rewards);
            assert!(state.read().page == Page::Rewards);
            assert!(state.read().busy);
            rsx! {}
        }
        VirtualDom::new(check).rebuild_in_place();
    }

    fn me(password_change_required: bool, cookie_setup_complete: bool) -> MeView {
        MeView {
            id: uuid(5),
            username: "admin".to_owned(),
            is_admin: true,
            active: true,
            must_change_password: password_change_required,
            onboarding: Onboarding {
                password_change_required,
                cookie_setup_complete,
                cookie_status: "pending".to_owned(),
                verification_available: false,
            },
            capabilities: Capabilities {
                reward_posting_available: false,
            },
        }
    }

    fn account(id: Uuid, visible: bool, detected: bool, uid: &str) -> GameAccount {
        GameAccount {
            id,
            hoyolab_account_id: uuid(100),
            game_kind: "genshin".to_owned(),
            game_uid: uid.to_owned(),
            region: "os_usa".to_owned(),
            visible,
            detected,
            last_detected_at: "2026-01-01T00:00:00Z".to_owned(),
        }
    }

    #[test]
    fn a_single_game_in_use_is_shown_alone_whatever_tab_was_chosen() {
        let of = |game: &str, n: u128| GameAccount {
            game_kind: game.to_owned(),
            ..account(uuid(n), true, true, &format!("8000000{n}"))
        };
        let hidden = |game: &str, n: u128| GameAccount {
            visible: false,
            ..of(game, n)
        };
        // Unknown list (loading, or its first load failed): both games with the tabs.
        let unknown = shown_games(None, "starrail");
        assert!(unknown.tabs());
        assert_eq!(unknown.games(), DASHBOARD_GAMES.to_vec());
        assert_eq!(unknown.active, "starrail");
        // No game in use: both empty panels stay, pointing to the UID settings.
        for accounts in [vec![], vec![hidden("genshin", 1), hidden("starrail", 2)]] {
            let none = shown_games(Some(&accounts), "genshin");
            assert!(none.tabs());
            assert_eq!(none.games(), DASHBOARD_GAMES.to_vec());
        }
        // Both in use: unchanged, the chosen tab is in front and swipes select by index.
        let both = [of("genshin", 1), of("starrail", 2)];
        for chosen in DASHBOARD_GAMES {
            let shown = shown_games(Some(&both), chosen);
            assert!(shown.tabs());
            assert_eq!(shown.active, chosen);
            assert_eq!(shown.games(), DASHBOARD_GAMES.to_vec());
            assert_eq!(
                shown.index(chosen),
                DASHBOARD_GAMES.iter().position(|g| *g == chosen).unwrap()
            );
        }
        assert_eq!(
            shown_games(Some(&both), "genshin").tab_at(1),
            Some("starrail")
        );
        assert_eq!(shown_games(Some(&both), "genshin").tab_at(2), None);
        // Either game alone, also when the chosen tab (stored, or a widget tap) is the
        // other one; a hidden or undetected UID of the other game does not count.
        for (game, other) in [("genshin", "starrail"), ("starrail", "genshin")] {
            let undetected = GameAccount {
                detected: false,
                ..of(other, 3)
            };
            let accounts = [of(game, 1), hidden(other, 2), undetected, of(game, 4)];
            for chosen in DASHBOARD_GAMES {
                let shown = shown_games(Some(&accounts), chosen);
                assert!(!shown.tabs());
                assert_eq!(shown.games(), vec![game]);
                assert_eq!(shown.active, game);
                assert_eq!(shown.index(game), 0);
                // The pager is off: no swipe target changes the stored tab.
                assert_eq!(shown.tab_at(0), None);
            }
        }
        // The state method reads the loaded list and the stored tab, which it keeps.
        let mut state = AppState::new(Page::Dashboard);
        state.dashboard_game = "genshin";
        assert!(state.shown_games().tabs());
        state.accounts = Some(vec![of("starrail", 2)]);
        assert_eq!(state.shown_games().active, "starrail");
        assert_eq!(state.dashboard_game, "genshin");
        state.accounts = Some(both.to_vec());
        assert_eq!(state.shown_games().active, "genshin");
    }

    #[test]
    fn visible_home_accounts_exclude_hidden_missing_and_undetected() {
        let keep = uuid(1);
        let rows = vec![
            account(keep, true, true, "600000000"),
            account(uuid(2), false, true, "700000000"),
            account(uuid(3), true, false, "800000000"),
            account(uuid(4), true, true, ""),
        ];
        let visible = visible_detected_accounts(&rows);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, keep);
    }

    #[test]
    fn game_selections_are_independent_and_reconcile_visibility() {
        let mut state = AppState::new(Page::Dashboard);
        let mut starrail = account(uuid(3), true, true, "700000001");
        starrail.game_kind = "starrail".to_owned();
        state.accounts = Some(vec![
            account(uuid(1), true, true, "600000001"),
            account(uuid(2), true, true, "600000002"),
            starrail,
            account(uuid(4), false, true, "600000004"),
            account(uuid(5), true, false, "600000005"),
            account(uuid(6), true, true, ""),
        ]);
        state.reconcile_dashboard_accounts();
        state.select_game_account("genshin", Some(uuid(2)));
        assert_eq!(state.selected_game_account("genshin"), Some(uuid(2)));
        assert_eq!(state.selected_game_account("starrail"), Some(uuid(3)));
        assert_eq!(
            select_game_account(Some(uuid(3)), state.account_rows(), "genshin"),
            Some(uuid(1))
        );
        state.accounts.as_mut().unwrap()[1].visible = false;
        state.reconcile_dashboard_accounts();
        assert_eq!(state.selected_game_account("genshin"), Some(uuid(1)));
        state.accounts.as_mut().unwrap()[0].detected = false;
        state.reconcile_dashboard_accounts();
        assert_eq!(state.selected_game_account("genshin"), None);
        assert_eq!(state.selected_game_account("starrail"), Some(uuid(3)));
        state.clear_owner_data();
        assert!(state.selected_accounts.is_empty());
    }

    #[test]
    fn readiness_requires_password_and_cookie_gates() {
        let mut state = AppState::new(Page::Dashboard);
        state.me = Some(me(false, false));
        assert!(!state.ready());
        state.me.as_mut().unwrap().onboarding.cookie_setup_complete = true;
        assert!(state.ready());
    }

    #[test]
    fn password_ok_does_not_require_cookie_setup() {
        let mut state = AppState::new(Page::Dashboard);
        state.me = Some(me(false, false));
        assert!(state.password_ok());
        assert!(!state.ready());
    }
}
