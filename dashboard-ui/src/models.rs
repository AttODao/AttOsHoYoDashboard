use serde::{Deserialize, Serialize};
#[cfg(target_arch = "wasm32")]
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct UserView {
    pub id: Uuid,
    pub username: String,
    pub is_admin: bool,
    pub active: bool,
    pub must_change_password: bool,
    #[serde(default)]
    pub last_login_at: Option<String>,
    /// Administrator listing only.
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub link_status: Option<String>,
    #[serde(default)]
    pub automatic_claims: Option<u64>,
    #[serde(default)]
    pub needs_attention: Option<bool>,
    #[serde(default)]
    pub hoyolab: Option<AdminLinkHealth>,
}

/// Stored HoYoLAB link health in the administrator listing (no identifiers).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct AdminLinkHealth {
    pub verified_at: Option<String>,
    pub status_fetched_at: Option<String>,
    pub games: Vec<AdminGameHealth>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct AdminGameHealth {
    pub game_kind: String,
    pub automatic: bool,
    pub setting_status: String,
    pub last_run: Option<AdminLastRun>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct AdminLastRun {
    pub state: String,
    pub ended_at: String,
    pub error_code: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: Uuid,
    pub action: String,
    pub created_at: String,
    pub actor: Option<String>,
    pub target: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct MeView {
    pub id: Uuid,
    pub username: String,
    pub is_admin: bool,
    pub active: bool,
    pub must_change_password: bool,
    pub onboarding: Onboarding,
    pub capabilities: Capabilities,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Onboarding {
    pub password_change_required: bool,
    pub cookie_setup_complete: bool,
    pub cookie_status: String,
    pub verification_available: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Capabilities {
    pub reward_posting_available: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CookieStatus {
    pub id: Option<Uuid>,
    pub hoyolab_uid: Option<String>,
    pub status: String,
    pub setup_complete: bool,
    pub updated_at: Option<String>,
    #[serde(default)]
    pub verified_at: Option<String>,
    pub verification_available: bool,
    /// The stored Cookie carries `cookie_token_v2` for code redemption (older servers omit
    /// it, which reads as carrying it so no hint shows).
    #[serde(default = "carries_redemption")]
    pub redemption_credentials: bool,
    /// A stored `stoken` renews the tokens when HoYoLAB rejects them (never the value;
    /// older servers omit it).
    #[serde(default)]
    pub renewal_credentials: bool,
    /// HoYoverse refused the stored `stoken` (which was then dropped).
    #[serde(default)]
    pub renewal_rejected: bool,
    #[serde(default)]
    pub renewal_rejected_at: Option<String>,
    /// When the stored `stoken` last renewed the tokens.
    #[serde(default)]
    pub renewed_at: Option<String>,
    /// What makes HoYoLAB accept the link again: `hoyoverse_login` or `cookie`.
    #[serde(default)]
    pub remedy: Option<String>,
}

fn carries_redemption() -> bool {
    true
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct GameAccount {
    pub id: Uuid,
    pub hoyolab_account_id: Uuid,
    pub game_kind: String,
    pub game_uid: String,
    pub region: String,
    pub visible: bool,
    pub detected: bool,
    pub last_detected_at: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct GameStatus {
    pub game_kind: String,
    pub game_uid: String,
    pub region: String,
    pub visible: bool,
    pub detected: bool,
    pub data: Option<DailySummary>,
    pub fetched_at: Option<String>,
    pub error_code: Option<String>,
    pub error_at: Option<String>,
    pub stale: bool,
}

/// Endgame challenge summary of one game account (current period per mode).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct GameChallenges {
    pub game_kind: String,
    pub game_uid: String,
    pub region: String,
    pub modes: Option<Vec<ChallengeMode>>,
    pub fetched_at: Option<String>,
    pub error_code: Option<String>,
    pub stale: bool,
}

/// Every progress field is optional: each mode reports a different subset, and an
/// absent value means unknown, never locked or empty.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChallengeMode {
    pub mode: String,
    pub unlocked: Option<bool>,
    pub has_data: Option<bool>,
    pub name: Option<String>,
    pub ends_at: Option<String>,
    pub stars: Option<i64>,
    pub max_floor: Option<String>,
    pub max_round: Option<i64>,
    pub difficulty: Option<i64>,
    pub best_seconds: Option<i64>,
    pub error_code: Option<String>,
}

/// Event calendar of one game account: running and announced banners and events.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct GameCalendar {
    pub game_kind: String,
    pub game_uid: String,
    pub region: String,
    pub items: Option<Vec<CalendarItem>>,
    pub fetched_at: Option<String>,
    pub error_code: Option<String>,
    pub stale: bool,
}

/// Time the primary resource of one game account spent at its cap in the last 7 days.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ResourceHistory {
    pub game_kind: String,
    pub game_uid: String,
    pub region: String,
    pub window_start: String,
    pub window_end: String,
    #[serde(default)]
    pub sample_count: i64,
    pub at_cap_seconds: i64,
    pub unknown_seconds: i64,
    #[serde(default)]
    pub segments: Vec<HistorySegment>,
}

/// A stretch of the window: `at_cap`, `below_cap` or `unknown`.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct HistorySegment {
    pub state: String,
    pub start: String,
    pub end: String,
    pub seconds: i64,
}

/// One banner or event; an absent value means unknown.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarItem {
    pub kind: String,
    pub id: Option<i64>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub starts_at: Option<String>,
    pub ends_at: Option<String>,
    pub finished: Option<bool>,
    pub locked: Option<bool>,
    pub progress: Option<i64>,
    pub progress_total: Option<i64>,
    pub featured: Vec<CalendarFeatured>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarFeatured {
    pub name: Option<String>,
    pub rarity: Option<i64>,
    pub icon: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DailySummary {
    pub current_resin: Option<i64>,
    pub max_resin: Option<i64>,
    pub current_home_coin: Option<i64>,
    pub max_home_coin: Option<i64>,
    pub finished_task_num: Option<i64>,
    pub total_task_num: Option<i64>,
    pub is_extra_task_reward_received: Option<bool>,
    pub resin_full_at: Option<String>,
    pub home_coin_full_at: Option<String>,
    pub current_stamina: Option<i64>,
    pub max_stamina: Option<i64>,
    pub current_reserve_stamina: Option<i64>,
    pub current_train_score: Option<i64>,
    pub max_train_score: Option<i64>,
    pub stamina_full_at: Option<String>,
    pub expeditions: Option<Vec<Expedition>>,
    pub remain_resin_discount_num: Option<i64>,
    pub resin_discount_num_limit: Option<i64>,
    pub current_expedition_num: Option<i64>,
    pub max_expedition_num: Option<i64>,
    /// Star Rail assignment slots and dispatched count (home-screen widget).
    pub total_expedition_num: Option<i64>,
    pub accepted_expedition_num: Option<i64>,
    pub transformer_obtained: Option<bool>,
    pub transformer_ready: Option<bool>,
    pub transformer_ready_at: Option<String>,
    pub current_rogue_score: Option<i64>,
    pub max_rogue_score: Option<i64>,
    pub weekly_cocoon_cnt: Option<i64>,
    pub weekly_cocoon_limit: Option<i64>,
    pub is_reserve_stamina_full: Option<bool>,
    pub rogue_tourn_weekly_unlocked: Option<bool>,
    pub rogue_tourn_weekly_cur: Option<i64>,
    pub rogue_tourn_weekly_max: Option<i64>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Expedition {
    pub status: Option<String>,
    pub name: Option<String>,
    pub avatar_side_icon: Option<String>,
    pub item_url: Option<String>,
    pub remained_time: Option<ExpeditionDuration>,
    pub remaining_time: Option<ExpeditionDuration>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ExpeditionDuration {
    Text(String),
    Seconds(i64),
}

impl ExpeditionDuration {
    /// Whole seconds when upstream reports a number or a decimal string.
    pub fn seconds(&self) -> Option<i64> {
        match self {
            Self::Text(text) => text.trim().parse().ok(),
            Self::Seconds(seconds) => Some(*seconds),
        }
    }
}

impl std::fmt::Display for ExpeditionDuration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(text) => f.write_str(text),
            Self::Seconds(seconds) => write!(f, "{seconds}s"),
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct RewardSetting {
    pub id: Uuid,
    pub game_kind: String,
    pub enabled: bool,
    pub local_time: String,
    pub auth_status: String,
    pub next_run_at: Option<String>,
    pub last_run: Option<LastRun>,
    pub is_sign: Option<bool>,
    #[serde(default)]
    pub total_sign_day: Option<i64>,
    #[serde(default)]
    pub today_award: Option<DailyAward>,
    pub last_checked_at: Option<String>,
    pub error_code: Option<String>,
    pub error_at: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyAward {
    pub name: String,
    pub count: i64,
    pub icon: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct LastRun {
    pub id: Uuid,
    pub state: String,
    pub ended_at: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct RewardRun {
    pub id: Uuid,
    pub setting_id: Uuid,
    pub game_kind: String,
    pub trigger: String,
    pub state: String,
    pub created_at: String,
    pub ended_at: Option<String>,
    pub attempt_count: i32,
    pub attempts: Vec<RewardAttempt>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct RewardAttempt {
    pub number: i32,
    pub outcome: String,
    pub error_code: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct NotificationChannelView {
    pub webhook_configured: bool,
    pub webhook_hint: Option<String>,
    pub webhook_format: String,
    pub language: String,
    pub events: std::collections::BTreeMap<String, bool>,
    pub last_delivery_at: Option<String>,
    pub last_delivery_ok: Option<bool>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PersonalNotificationView {
    #[serde(flatten)]
    pub channel: NotificationChannelView,
    /// Per-notice choices for the app inbox; the Webhook's are `channel.events`.
    #[serde(default)]
    pub app_events: std::collections::BTreeMap<String, bool>,
    pub resin_warn_hours: i32,
    pub daily_reminder_time: String,
    pub weekly_reminder_time: String,
}

#[allow(dead_code)]
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct NotificationTestResult {
    pub webhook: String,
    #[serde(default)]
    pub app: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerSettings {
    pub timezone_offset: String,
    #[serde(default)]
    pub timezone: Option<String>,
    pub session_ttl_days: i64,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PasskeyView {
    pub id: Uuid,
    pub label: String,
    pub created_at: String,
    #[serde(default)]
    pub last_used_at: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiTokenView {
    pub id: Uuid,
    pub name: String,
    pub scope: String,
    pub created_at: String,
    #[serde(default)]
    pub last_used_at: Option<String>,
}

/// One problem in a settings file, from the import preview.
#[derive(Clone, PartialEq, Debug, Deserialize)]
pub struct SettingsFieldError {
    /// A path such as `rewards[0].local_time`; `$` is the whole file.
    pub field: String,
    pub code: String,
}

/// One setting a settings import changes.
#[derive(Clone, PartialEq, Debug, Deserialize)]
pub struct SettingsChange {
    pub section: String,
    #[serde(default)]
    pub game_kind: Option<String>,
    #[serde(default)]
    pub game_uid: Option<String>,
    pub setting: String,
    pub from: serde_json::Value,
    pub to: serde_json::Value,
}

/// A settings file entry the import leaves alone, and why.
#[derive(Clone, PartialEq, Debug, Deserialize)]
pub struct SettingsSkipped {
    pub section: String,
    pub game_kind: String,
    #[serde(default)]
    pub game_uid: Option<String>,
    pub reason: String,
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Deserialize)]
pub struct SettingsWebhookNote {
    pub in_file: bool,
    pub configured: bool,
}

/// `POST /me/settings/import/preview` and `POST /me/settings/import`: the planned or
/// applied changes, or (preview only) the file's problems.
#[derive(Clone, PartialEq, Debug, Deserialize)]
pub struct SettingsImportReport {
    pub valid: bool,
    #[serde(default)]
    pub changes: Vec<SettingsChange>,
    #[serde(default)]
    pub skipped: Vec<SettingsSkipped>,
    #[serde(default)]
    pub webhook: SettingsWebhookNote,
    #[serde(default)]
    pub errors: Vec<SettingsFieldError>,
}

/// The one response that carries an API token's plaintext; never Debug or Serialize it.
#[derive(Deserialize)]
pub struct IssuedApiToken {
    pub name: String,
    pub token: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionView {
    pub id: Uuid,
    pub created_at: String,
    pub last_seen_at: Option<String>,
    pub expires_at: String,
    pub user_agent: Option<String>,
    pub current: bool,
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PasskeyChallenge {
    pub challenge_id: Uuid,
    pub options: Value,
}

#[derive(Clone, PartialEq, Deserialize)]
pub struct AppLoginCode {
    pub code: String,
}

/// `GET /codes`: the shared code list and the state of its source.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CodeCatalogue {
    /// The administrator's server-wide switch.
    pub enabled: bool,
    pub last_success_at: Option<String>,
    /// Failed fetches since the last success (older servers omit it: no warning).
    #[serde(default)]
    pub consecutive_failures: i32,
    #[serde(default)]
    pub next_fetch_at: Option<String>,
    pub codes: Vec<CatalogueCode>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogueCode {
    pub id: Uuid,
    pub game_kind: String,
    pub code: String,
    /// The source's free English text; may be empty.
    pub rewards: String,
    pub first_seen_at: String,
}

/// `GET /code-settings`: one detected UID and its mode (`off`, `notify`, `auto`).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CodeSetting {
    pub game_account_id: Uuid,
    pub game_kind: String,
    pub game_uid: String,
    pub region: String,
    pub mode: String,
}

/// `GET /code-history`: one code on one UID with its latest state.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CodeHistoryEntry {
    pub game_account_id: Uuid,
    pub game_kind: String,
    pub game_uid: String,
    pub code_id: Option<Uuid>,
    pub code: String,
    /// `catalogue` or `manual` (entered by the owner).
    #[serde(default)]
    pub source: String,
    pub state: String,
    /// HoYoLAB's numeric retcode of this UID's last answer (older servers omit it). Kept for
    /// the API contract; the UI never renders it (operators read it in the log and metrics).
    #[serde(default)]
    pub retcode: Option<i64>,
    pub updated_at: Option<String>,
    #[serde(default)]
    pub next_attempt_at: Option<String>,
    pub redeem_url: Option<String>,
}

/// `GET /code-redemption`: what redemption can do for the owner right now.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CodeRedemption {
    /// The server can redeem and the administrator's switch is on.
    pub available: bool,
    /// The Cookie carries `cookie_token_v2`.
    pub redemption_credentials: bool,
    /// `cookie_invalid` or `captcha_required` while redemption is paused.
    pub action_required: Option<String>,
    pub action_at: Option<String>,
    /// HoYoLAB's numeric retcode for the answer that paused redemption. Not rendered, like
    /// `CodeHistoryEntry::retcode`.
    #[serde(default)]
    pub action_retcode: Option<i64>,
    /// When the current Cookie was last verified (registering one verifies it).
    #[serde(default)]
    pub cookie_verified_at: Option<String>,
    /// The pause came right after the current Cookie was registered.
    #[serde(default)]
    pub action_after_cookie_update: bool,
    /// For a Cookie pause: `hoyoverse_login` once HoYoverse also refused the stored
    /// `stoken`, `cookie` otherwise.
    #[serde(default)]
    pub remedy: Option<String>,
    pub pending: u64,
    /// The detected UIDs outside `auto` and how many listed codes "redeem all listed
    /// codes" would queue for each now (older servers omit it: no button).
    #[serde(default)]
    pub bulk: Vec<BulkCandidate>,
}

/// One UID outside `auto` in `CodeRedemption::bulk`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BulkCandidate {
    pub game_account_id: Uuid,
    pub game_kind: String,
    pub game_uid: String,
    pub region: String,
    /// `off` or `notify`; the request never changes it.
    pub mode: String,
    pub codes: u64,
}

/// `POST /code-redemption/listed`: what was queued, and what was left out, in total.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BulkSummary {
    pub queued: u64,
    /// Listed codes the UIDs already had a ledger row for.
    pub already_recorded: u64,
    /// Listed codes HoYoLAB rejected for everyone.
    pub rejected: u64,
}

/// `GET /admin/codes`.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct AdminCodes {
    pub enabled: bool,
    pub interval_minutes: i32,
    pub source_host: String,
    pub last_attempt_at: Option<String>,
    pub last_success_at: Option<String>,
    pub consecutive_failures: i32,
    pub last_error: Option<String>,
    pub next_fetch_at: Option<String>,
    pub catalogue: std::collections::BTreeMap<String, AdminCodeCount>,
    pub redemption: AdminRedemptionCounts,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct AdminCodeCount {
    pub listed: u64,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct AdminRedemptionCounts {
    pub auto_users: u64,
    pub action_required_users: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn me_view_is_flat_and_parses_onboarding_capabilities() {
        let value = json!({
            "id":"018f4f5a-0b01-7cc1-9e11-111111111111",
            "username":"admin",
            "is_admin":true,
            "active":true,
            "must_change_password":false,
            "onboarding":{
                "password_change_required":false,
                "cookie_setup_complete":true,
                "cookie_status":"verified",
                "verification_available":true
            },
            "capabilities":{"reward_posting_available":false}
        });
        let parsed: MeView = serde_json::from_value(value).unwrap();
        assert_eq!(parsed.username, "admin");
        assert!(!parsed.must_change_password);
        assert_eq!(parsed.onboarding.cookie_status, "verified");
        assert!(!parsed.capabilities.reward_posting_available);
    }

    #[test]
    fn daily_summary_uses_backend_field_names_only() {
        let value = json!({
            "current_resin": 12,
            "max_resin": 160,
            "current_home_coin": 500,
            "max_home_coin": 2400,
            "finished_task_num": 3,
            "total_task_num": 4,
            "is_extra_task_reward_received": false,
            "resin_full_at": "2026-01-01T00:00:00Z",
            "home_coin_full_at": "2026-01-02T00:00:00Z",
            "current_stamina": 20,
            "max_stamina": 240,
            "current_reserve_stamina": 1000,
            "current_train_score": 200,
            "max_train_score": 500,
            "stamina_full_at": "2026-01-03T00:00:00Z",
            "expeditions": [
                {"status":"Ongoing","name":"A","remained_time":"01:02:03","avatar_side_icon":"https://upload-os-bbs.hoyolab.com/synthetic-avatar.png"},
                {"status":"Finished","name":"B","remaining_time":0,"item_url":"https://act-upload.hoyolab.com/synthetic-item.png"}
            ]
        });
        let parsed: DailySummary = serde_json::from_value(value).unwrap();
        assert_eq!(parsed.current_reserve_stamina, Some(1000));
        let expeditions = parsed.expeditions.unwrap();
        assert_eq!(
            expeditions[0].avatar_side_icon.as_deref(),
            Some("https://upload-os-bbs.hoyolab.com/synthetic-avatar.png")
        );
        assert!(expeditions[0].item_url.is_none());
        assert_eq!(
            expeditions[1].item_url.as_deref(),
            Some("https://act-upload.hoyolab.com/synthetic-item.png")
        );
        assert!(expeditions[1].avatar_side_icon.is_none());
        assert_eq!(
            expeditions[0].remained_time.as_ref().unwrap().to_string(),
            "01:02:03"
        );
        assert_eq!(
            expeditions[1].remaining_time.as_ref().unwrap().to_string(),
            "0s"
        );
        for field in ["remained_time", "remaining_time"] {
            for (value, expected) in [(json!(120), "120s"), (json!("120"), "120")] {
                let expedition: Expedition = serde_json::from_value(json!({field: value})).unwrap();
                let duration = expedition
                    .remained_time
                    .or(expedition.remaining_time)
                    .unwrap();
                assert_eq!(duration.to_string(), expected);
                assert_eq!(duration.seconds(), Some(120));
            }
        }
        assert_eq!(ExpeditionDuration::Text("01:02:03".into()).seconds(), None);
    }

    #[test]
    fn reward_run_history_shape_parses_attempts() {
        let id = "018f4f5a-0b01-7cc1-9e11-222222222222";
        let value = json!({
            "id": id,
            "setting_id": "018f4f5a-0b01-7cc1-9e11-333333333333",
            "game_kind":"genshin",
            "trigger":"manual",
            "state":"done",
            "created_at":"2026-01-01T00:00:00Z",
            "ended_at":null,
            "attempt_count":1,
            "attempts":[{"number":1,"outcome":"ok","error_code":null,"started_at":"2026-01-01T00:00:00Z","finished_at":null}]
        });
        let parsed: RewardRun = serde_json::from_value(value).unwrap();
        assert_eq!(parsed.id.to_string(), id);
        assert_eq!(parsed.attempts[0].number, 1);
        assert_eq!(parsed.attempts[0].error_code, None);
    }
}
