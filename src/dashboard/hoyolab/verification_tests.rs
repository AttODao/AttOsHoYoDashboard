//! Synthetic principal contracts exercise policy, never claim live token binding proof.
use super::{
    credentials::{CookieKey, Credentials},
    gateway::{DailyAward, DailyState, Gateway, LiveGateway, SignState},
    store::CookieStore,
};
use crate::dashboard::{
    auth::{
        password::token_hash,
        sessions::{Credential, Identity, Sessions},
    },
    db::entities::{
        game_account, hoyolab_account, redemption_code_setting, reward_guard, reward_setting,
    },
    error::Error,
    test_support::TestDatabase,
};
use attoshoyodashboard::{
    game::GameKind,
    hoyolab::{RecordAccount, Result as UpstreamResult},
    models::account::Account,
};
use chrono::Utc;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter, Set};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

#[derive(Clone)]
struct Mock {
    state: Arc<Mutex<State>>,
    pause: Option<Arc<(Notify, Notify)>>,
}
struct State {
    account: String,
    community: String,
    roles: Value,
    headers: Vec<String>,
}
impl Mock {
    fn new(uid: &str) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                account: uid.into(),
                community: uid.into(),
                roles: json!([{ "game_biz":"hk4e_global","region":"os_asia","game_uid":"1001"}]),
                headers: vec![],
            })),
            pause: None,
        }
    }
}
impl Gateway for Mock {
    async fn identity(&self, cookie: &Credentials) -> UpstreamResult<(String, String)> {
        let result = {
            let mut state = self.state.lock().unwrap();
            state.headers.push(cookie.as_str().into());
            (state.account.clone(), state.community.clone())
        };
        if let Some(pause) = &self.pause {
            pause.0.notify_one();
            pause.1.notified().await;
        }
        Ok(result)
    }
    async fn roles(&self, cookie: &Credentials) -> UpstreamResult<Vec<Account>> {
        let mut state = self.state.lock().unwrap();
        state.headers.push(cookie.as_str().into());
        Ok(serde_json::from_value(state.roles.clone()).unwrap())
    }
    async fn note(&self, _: &Credentials, _: GameKind, _: &RecordAccount) -> UpstreamResult<Value> {
        panic!("unexpected note request")
    }
    async fn challenge(
        &self,
        _: &Credentials,
        _: attoshoyodashboard::challenge::Challenge,
        _: &RecordAccount,
    ) -> UpstreamResult<Value> {
        panic!("unexpected challenge request")
    }
    async fn calendar(
        &self,
        _: &Credentials,
        _: GameKind,
        _: &RecordAccount,
    ) -> UpstreamResult<Value> {
        panic!("unexpected calendar request")
    }
    async fn daily(&self, _: &Credentials, _: GameKind) -> UpstreamResult<DailyState> {
        panic!("unexpected daily request")
    }
    async fn sign(&self, _: &Credentials, _: GameKind) -> UpstreamResult<SignState> {
        panic!("unexpected sign request")
    }

    async fn awards(&self, _: &Credentials, _: GameKind) -> UpstreamResult<Vec<DailyAward>> {
        panic!("unexpected awards request")
    }
}
fn key() -> Arc<CookieKey> {
    Arc::new(CookieKey::from_hex(&"11".repeat(32)).unwrap())
}
fn cookie(uid: &str) -> String {
    format!(
        "ltuid_v2={uid}; ltoken_v2=v2_synthetic_token; ltmid_v2=synthetic_mid; unrelated=discarded"
    )
}
async fn row<G: Gateway>(store: &CookieStore<G>, owner: uuid::Uuid) -> hoyolab_account::Model {
    hoyolab_account::Entity::find()
        .filter(hoyolab_account::Column::OwnerUserId.eq(owner))
        .one(&store.db)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn live_store_does_not_treat_pending_cookie_submission_as_verified_link() {
    let fixture = TestDatabase::new().await;
    let (_, actor) = fixture.ready_admin().await;
    let store = CookieStore::<LiveGateway>::new(fixture.db.clone(), key());
    store.submit(&actor, &cookie("42")).await.unwrap();
    // Readiness must still reject a Cookie claim before any upstream call.
    assert!(matches!(
        store.ready_link(&actor).await,
        Err(Error::InitialSetupRequired)
    ));
    let row = row(&store, actor.user.id).await;
    assert_eq!(row.hoyolab_uid, None);
    assert_eq!(row.auth_status, "pending_verification");
}
#[tokio::test]
async fn mock_consensus_seals_verified_context_and_creates_hidden_uids_off_settings() {
    let fixture = TestDatabase::new().await;
    let (_, actor) = fixture.ready_admin().await;
    let gateway = Mock::new("42");
    let store = CookieStore::for_test(fixture.db.clone(), key(), gateway.clone());
    store.submit(&actor, &cookie("42")).await.unwrap();
    store.verify(&actor).await.unwrap();
    let link = row(&store, actor.user.id).await;
    assert_eq!(link.hoyolab_uid.as_deref(), Some("42"));
    assert_eq!(link.credential_version, 2);
    assert!(
        store
            .key
            .open(
                actor.user.id,
                Some("42"),
                link.sealed_credentials().unwrap()
            )
            .is_ok()
    );
    assert!(
        store
            .key
            .open(actor.user.id, None, link.sealed_credentials().unwrap())
            .is_err()
    );
    let roles = game_account::Entity::find()
        .filter(game_account::Column::HoyolabAccountId.eq(link.id))
        .all(&store.db)
        .await
        .unwrap();
    assert_eq!(roles.len(), 1);
    assert!(!roles[0].visible);
    assert!(roles[0].detected);
    let settings = reward_setting::Entity::find()
        .filter(reward_setting::Column::HoyolabAccountId.eq(link.id))
        .all(&store.db)
        .await
        .unwrap();
    assert_eq!(settings.len(), 2);
    for setting in settings {
        assert!(!setting.enabled);
        assert_eq!(setting.local_time, "06:00");
        assert_eq!(setting.next_run_at, None);
        assert!(
            !reward_guard::Entity::find_by_id(setting.id)
                .one(&store.db)
                .await
                .unwrap()
                .unwrap()
                .post_may_have_happened
        );
    }
    let headers = &gateway.state.lock().unwrap().headers;
    assert_eq!(headers.len(), 2);
    assert!(headers.iter().all(|header| !header.contains("unrelated")));
}
#[tokio::test]
async fn candidate_or_claim_mismatch_never_promotes_and_uid_collision_does_not_reveal_owner() {
    let fixture = TestDatabase::new().await;
    let (accounts, actor) = fixture.ready_admin().await;
    let gateway = Mock::new("42");
    let store = CookieStore::for_test(fixture.db.clone(), key(), gateway.clone());
    store.submit(&actor, &cookie("42")).await.unwrap();
    gateway.state.lock().unwrap().community = "43".into();
    assert!(matches!(store.verify(&actor).await, Err(Error::Forbidden)));
    assert_eq!(row(&store, actor.user.id).await.hoyolab_uid, None);
    gateway.state.lock().unwrap().community = "42".into();
    store.verify(&actor).await.unwrap();
    let other = accounts
        .create_user(
            &actor,
            "collision-user".into(),
            "temporary-password-123".into(),
        )
        .await
        .unwrap();
    let (_, session) = accounts
        .login(other.username.clone(), "temporary-password-123".into())
        .await
        .unwrap();
    let login = Sessions::authenticate(&accounts.db, &token_hash(&session.token).unwrap())
        .await
        .unwrap();
    let (_, session) = accounts
        .change_password(
            &login,
            Some("temporary-password-123".into()),
            "changed-password-123".into(),
        )
        .await
        .unwrap();
    let other = Sessions::authenticate(&accounts.db, &token_hash(&session.token).unwrap())
        .await
        .unwrap();
    store.submit(&other, &cookie("42")).await.unwrap();
    assert!(matches!(store.verify(&other).await, Err(Error::Forbidden)));
    assert_eq!(row(&store, other.user.id).await.hoyolab_uid, None);
}
#[tokio::test]
async fn same_uid_update_preserves_visibility_and_schedules_only_the_next_tick() {
    let fixture = TestDatabase::new().await;
    let (_, actor) = fixture.ready_admin().await;
    let gateway = Mock::new("42");
    let store = CookieStore::for_test(fixture.db.clone(), key(), gateway.clone());
    store.submit(&actor, &cookie("42")).await.unwrap();
    store.verify(&actor).await.unwrap();
    let link = row(&store, actor.user.id).await;
    let game = game_account::Entity::find()
        .one(&store.db)
        .await
        .unwrap()
        .unwrap();
    let mut game = game.into_active_model();
    game.visible = Set(true);
    let game = game.update(&store.db).await.unwrap();
    let setting = reward_setting::Entity::find()
        .one(&store.db)
        .await
        .unwrap()
        .unwrap();
    let mut setting = setting.into_active_model();
    setting.enabled = Set(true);
    setting.next_run_at = Set(Some(Utc::now() - chrono::Duration::days(1)));
    let setting = setting.update(&store.db).await.unwrap();
    gateway.state.lock().unwrap().roles = json!([
        { "game_biz":"hk4e_global","region":"os_asia","game_uid":"1001" },
        { "game_biz":"hk4e_global","region":"os_asia","game_uid":"001001" },
        { "game_biz":"hk4e_global","region":"os_usa","game_uid":"1001" },
        { "game_biz":"unsupported","region":"invalid region","game_uid":"not-a-uid" }
    ]);
    store.submit(&actor, &cookie("42")).await.unwrap();
    let updated = row(&store, actor.user.id).await;
    assert_eq!(updated.id, link.id);
    assert_eq!(updated.hoyolab_uid, link.hoyolab_uid);
    assert_eq!(updated.credential_version, link.credential_version + 1);
    let roles = game_account::Entity::find()
        .filter(game_account::Column::HoyolabAccountId.eq(link.id))
        .all(&store.db)
        .await
        .unwrap();
    assert_eq!(roles.len(), 2);
    let existing = roles.iter().find(|row| row.region == "os_asia").unwrap();
    assert_eq!(existing.id, game.id);
    assert_eq!(existing.game_uid, "1001");
    assert!(existing.visible);
    assert!(existing.detected);
    assert!(existing.last_detected_at >= game.last_detected_at);
    let new_region = roles.iter().find(|row| row.region == "os_usa").unwrap();
    assert_ne!(new_region.id, game.id);
    assert_eq!(new_region.game_uid, "1001");
    assert!(!new_region.visible);
    assert!(new_region.detected);
    assert!(
        reward_setting::Entity::find_by_id(setting.id)
            .one(&store.db)
            .await
            .unwrap()
            .unwrap()
            .next_run_at
            .unwrap()
            > Utc::now()
    );
    gateway.state.lock().unwrap().roles = json!([]);
    store.sync(&actor).await.unwrap();
    let missing = game_account::Entity::find_by_id(game.id)
        .one(&store.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(missing.id, game.id);
    assert!(missing.visible);
    assert!(!missing.detected);
    gateway.state.lock().unwrap().roles =
        json!([{ "game_biz":"hk4e_global","region":"os_asia","game_uid":"1001"}]);
    store.sync(&actor).await.unwrap();
    let found = game_account::Entity::find_by_id(game.id)
        .one(&store.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.id, game.id);
    assert!(found.visible);
    assert!(found.detected);
    gateway.state.lock().unwrap().account = "43".into();
    gateway.state.lock().unwrap().community = "43".into();
    assert!(matches!(
        store.submit(&actor, &cookie("43")).await,
        Err(Error::Forbidden)
    ));
    assert_eq!(
        row(&store, actor.user.id).await.credential_version,
        updated.credential_version
    );
}
#[tokio::test]
async fn disabling_during_identity_get_prevents_link_promotion() {
    let fixture = TestDatabase::new().await;
    let (accounts, admin) = fixture.ready_admin().await;
    let user = accounts
        .create_user(
            &admin,
            "paused-user".into(),
            "temporary-password-123".into(),
        )
        .await
        .unwrap();
    let (_, session) = accounts
        .login(user.username, "temporary-password-123".into())
        .await
        .unwrap();
    let first = Sessions::authenticate(&accounts.db, &token_hash(&session.token).unwrap())
        .await
        .unwrap();
    let (_, session) = accounts
        .change_password(
            &first,
            Some("temporary-password-123".into()),
            "changed-password-123".into(),
        )
        .await
        .unwrap();
    let actor = Sessions::authenticate(&accounts.db, &token_hash(&session.token).unwrap())
        .await
        .unwrap();
    let pause = Arc::new((Notify::new(), Notify::new()));
    let mut gateway = Mock::new("42");
    gateway.pause = Some(pause.clone());
    let store = Arc::new(CookieStore::for_test(fixture.db.clone(), key(), gateway));
    store.submit(&actor, &cookie("42")).await.unwrap();
    let task = {
        let store = store.clone();
        let actor = Identity {
            token_hash: actor.token_hash.clone(),
            user: actor.user.clone(),
            credential: Credential::Session {
                expires_at: actor.session_expires_at().unwrap(),
            },
        };
        tokio::spawn(async move { store.verify(&actor).await })
    };
    pause.0.notified().await;
    accounts
        .set_active(&admin, actor.user.id, false)
        .await
        .unwrap();
    pause.1.notify_one();
    assert!(matches!(task.await.unwrap(), Err(Error::Unauthorized)));
    assert_eq!(row(&store, actor.user.id).await.hoyolab_uid, None);
}

#[tokio::test]
async fn removing_a_verified_cookie_keeps_the_uid_binding_and_turns_claiming_and_codes_off() {
    let fixture = TestDatabase::new().await;
    let (_, actor) = fixture.ready_admin().await;
    let gateway = Mock::new("42");
    let store = CookieStore::for_test(fixture.db.clone(), key(), gateway.clone());
    store.submit(&actor, &cookie("42")).await.unwrap();
    store.verify(&actor).await.unwrap();
    let verified = row(&store, actor.user.id).await;
    assert!(verified.verified_at.is_some());
    let settings = reward_setting::Entity::find()
        .filter(reward_setting::Column::HoyolabAccountId.eq(verified.id))
        .all(&store.db)
        .await
        .unwrap();
    for setting in settings {
        let mut setting = setting.into_active_model();
        setting.enabled = Set(true);
        setting.next_run_at = Set(Some(Utc::now()));
        setting.update(&store.db).await.unwrap();
    }
    let uid = game_account::ActiveModel {
        id: Set(uuid::Uuid::new_v4()),
        hoyolab_account_id: Set(verified.id),
        game_kind: Set("genshin".to_owned()),
        game_uid: Set("800000042".to_owned()),
        region: Set("os_asia".to_owned()),
        visible: Set(true),
        detected: Set(true),
        last_detected_at: Set(Utc::now()),
    }
    .insert(&store.db)
    .await
    .unwrap()
    .id;
    redemption_code_setting::ActiveModel {
        game_account_id: Set(uid),
        mode: Set("notify".to_owned()),
        enabled_at: Set(Some(Utc::now())),
        updated_at: Set(Utc::now()),
    }
    .insert(&store.db)
    .await
    .unwrap();

    store.remove_cookie(&actor).await.unwrap();
    let removed = row(&store, actor.user.id).await;
    assert_eq!(removed.auth_status, "removed");
    assert_eq!(removed.hoyolab_uid.as_deref(), Some("42"));
    assert!(removed.encrypted_credentials.is_none());
    assert!(removed.credential_version > verified.credential_version);
    // Status stays readable without a Cookie, and nothing can use the link.
    assert_eq!(
        store.status(&actor).await.unwrap().unwrap().auth_status,
        "removed"
    );
    assert!(matches!(
        store.ready_link(&actor).await,
        Err(Error::InitialSetupRequired)
    ));
    assert!(matches!(
        store.verify(&actor).await,
        Err(Error::InitialSetupRequired)
    ));
    assert!(store.stored_cookie(actor.user.id).await.unwrap().is_none());
    for setting in reward_setting::Entity::find()
        .filter(reward_setting::Column::HoyolabAccountId.eq(removed.id))
        .all(&store.db)
        .await
        .unwrap()
    {
        assert!(!setting.enabled);
        assert!(setting.next_run_at.is_none());
    }
    // Redemption-code modes turn off with automatic claiming; the UID row stays.
    let code_mode = redemption_code_setting::Entity::find_by_id(uid)
        .one(&store.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(code_mode.mode, "off");
    assert_eq!(code_mode.enabled_at, None);
    assert!(matches!(
        store.remove_cookie(&actor).await,
        Err(Error::NotFound)
    ));

    // Only the same HoYoLAB account can restore the link, on the same row.
    assert!(matches!(
        store.submit(&actor, &cookie("43")).await,
        Err(Error::Forbidden)
    ));
    store.submit(&actor, &cookie("42")).await.unwrap();
    let restored = row(&store, actor.user.id).await;
    assert_eq!(restored.id, verified.id);
    assert_eq!(restored.auth_status, "verified");
    assert!(restored.encrypted_credentials.is_some());
}

#[tokio::test]
async fn removing_an_unverified_cookie_deletes_the_pending_link() {
    let fixture = TestDatabase::new().await;
    let (_, actor) = fixture.ready_admin().await;
    let store = CookieStore::for_test(fixture.db.clone(), key(), Mock::new("42"));
    assert!(matches!(
        store.remove_cookie(&actor).await,
        Err(Error::NotFound)
    ));
    store.submit(&actor, &cookie("42")).await.unwrap();
    store.remove_cookie(&actor).await.unwrap();
    assert!(store.status(&actor).await.unwrap().is_none());
}

fn redeeming_cookie(uid: &str, account: &str) -> String {
    format!(
        "{}; cookie_token_v2=synthetic_cookie_token; account_id_v2={account}; account_mid_v2=synthetic_mid",
        cookie(uid)
    )
}

#[tokio::test]
async fn redemption_credentials_follow_each_verified_cookie_and_never_reach_reads() {
    use crate::dashboard::db::entities::redemption_ledger;
    let fixture = TestDatabase::new().await;
    let (_, actor) = fixture.ready_admin().await;
    let gateway = Mock::new("42");
    let store = CookieStore::for_test(fixture.db.clone(), key(), gateway.clone());
    // A cookie_token naming another account is refused before anything is stored.
    assert!(matches!(
        store.submit(&actor, &redeeming_cookie("42", "43")).await,
        Err(Error::Invalid(_))
    ));
    assert!(store.status(&actor).await.unwrap().is_none());
    store
        .submit(&actor, &redeeming_cookie("42", "42"))
        .await
        .unwrap();
    assert!(row(&store, actor.user.id).await.redemption_credentials);
    store.verify(&actor).await.unwrap();
    let link = row(&store, actor.user.id).await;
    assert!(link.redemption_credentials);
    let opened = store
        .key
        .open(
            actor.user.id,
            Some("42"),
            link.sealed_credentials().unwrap(),
        )
        .unwrap();
    assert_eq!(
        opened.redemption(),
        Some(
            "cookie_token_v2=synthetic_cookie_token; account_id_v2=42; account_mid_v2=synthetic_mid"
        )
    );
    // Identity checks and role reads never carry the redemption token.
    assert!(
        gateway
            .state
            .lock()
            .unwrap()
            .headers
            .iter()
            .all(|header| !header.contains("cookie_token"))
    );

    // `auto` on a UID, a CAPTCHA pause and the code it stopped.
    let uid = game_account::Entity::find()
        .filter(game_account::Column::HoyolabAccountId.eq(link.id))
        .one(&store.db)
        .await
        .unwrap()
        .unwrap()
        .id;
    redemption_code_setting::ActiveModel {
        game_account_id: Set(uid),
        mode: Set("auto".to_owned()),
        enabled_at: Set(Some(Utc::now())),
        updated_at: Set(Utc::now()),
    }
    .insert(&store.db)
    .await
    .unwrap();
    let mut paused = link.clone().into_active_model();
    paused.redemption_action = Set(Some("captcha_required".to_owned()));
    paused.redemption_action_at = Set(Some(Utc::now()));
    paused.update(&store.db).await.unwrap();
    for (code, state) in [
        ("CAPTCHACODE", "captcha_required"),
        ("DONECODE", "redeemed"),
    ] {
        redemption_ledger::ActiveModel {
            game_account_id: Set(uid),
            code: Set(code.to_owned()),
            source: Set("catalogue".to_owned()),
            state: Set(state.to_owned()),
            posts: Set(1),
            retcode: Set(None),
            next_attempt_at: Set(None),
            last_sent_at: Set(Some(Utc::now())),
            created_at: Set(Utc::now()),
            updated_at: Set(Utc::now()),
        }
        .insert(&store.db)
        .await
        .unwrap();
    }
    let ledger_state = |code: &'static str| {
        let db = store.db.clone();
        async move {
            redemption_ledger::Entity::find_by_id((uid, code.to_owned()))
                .one(&db)
                .await
                .unwrap()
                .unwrap()
                .state
        }
    };

    // Verifying the stored Cookie again is not the owner's action: the pause stays.
    store.verify(&actor).await.unwrap();
    assert_eq!(
        row(&store, actor.user.id)
            .await
            .redemption_action
            .as_deref(),
        Some("captcha_required")
    );
    assert_eq!(ledger_state("CAPTCHACODE").await, "captcha_required");

    // A Cookie update without cookie_token_v2: no redemption, `auto` becomes `notify`,
    // the pause ends and the code it stopped waits again (never the redeemed one).
    store.submit(&actor, &cookie("42")).await.unwrap();
    let updated = row(&store, actor.user.id).await;
    assert!(!updated.redemption_credentials);
    assert_eq!(updated.redemption_action, None);
    assert!(updated.credential_version > link.credential_version);
    let mode = redemption_code_setting::Entity::find_by_id(uid)
        .one(&store.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(mode.mode, "notify");
    assert_eq!(ledger_state("CAPTCHACODE").await, "pending");
    assert_eq!(ledger_state("DONECODE").await, "redeemed");

    // Registering the full Cookie again restores the credentials; the mode stays.
    store
        .submit(&actor, &redeeming_cookie("42", "42"))
        .await
        .unwrap();
    assert!(row(&store, actor.user.id).await.redemption_credentials);
    // Removal forgets them and keeps the ledger.
    store.remove_cookie(&actor).await.unwrap();
    let removed = row(&store, actor.user.id).await;
    assert!(!removed.redemption_credentials);
    assert_eq!(ledger_state("DONECODE").await, "redeemed");
}

#[tokio::test]
async fn a_cookie_update_during_a_cookie_pause_replaces_the_redemption_token_and_reopens() {
    use crate::dashboard::db::entities::redemption_ledger;
    let fixture = TestDatabase::new().await;
    let (_, actor) = fixture.ready_admin().await;
    let store = CookieStore::for_test(fixture.db.clone(), key(), Mock::new("42"));
    store
        .submit(&actor, &redeeming_cookie("42", "42"))
        .await
        .unwrap();
    store.verify(&actor).await.unwrap();
    let before = row(&store, actor.user.id).await;
    let uid = game_account::Entity::find()
        .filter(game_account::Column::HoyolabAccountId.eq(before.id))
        .one(&store.db)
        .await
        .unwrap()
        .unwrap()
        .id;
    // The worker paused the link for a Cookie answer and stopped two codes.
    let mut paused = before.clone().into_active_model();
    paused.redemption_action = Set(Some("cookie_invalid".to_owned()));
    paused.redemption_action_at = Set(Some(Utc::now()));
    paused.update(&store.db).await.unwrap();
    for (code, state, retcode) in [
        ("COOKIECODE", "cookie_invalid", -1071),
        ("NOTFOUNDCODE", "no_game_account", -1073),
    ] {
        redemption_ledger::ActiveModel {
            game_account_id: Set(uid),
            code: Set(code.to_owned()),
            source: Set("manual".to_owned()),
            state: Set(state.to_owned()),
            posts: Set(1),
            retcode: Set(Some(retcode)),
            next_attempt_at: Set(None),
            last_sent_at: Set(Some(Utc::now())),
            created_at: Set(Utc::now()),
            updated_at: Set(Utc::now()),
        }
        .insert(&store.db)
        .await
        .unwrap();
    }
    // A newly copied Cookie: another cookie_token_v2 and the Cookie's own account_mid_v2,
    // pasted as a DevTools header line with token-shaped values.
    let fresh = format!(
        "Cookie: {}; cookie_token_v2=v2_FRESH.token-AB_c%3D==; account_id_v2=42; account_mid_v2=fresh_mid_1",
        cookie("42")
    );
    store.submit(&actor, &fresh).await.unwrap();
    let after = row(&store, actor.user.id).await;
    assert_eq!(after.auth_status, "verified");
    assert!(after.credential_version > before.credential_version);
    assert!(after.verified_at >= before.verified_at);
    assert!(after.redemption_credentials);
    assert_eq!(after.redemption_action, None);
    assert_eq!(after.redemption_action_at, None);
    let opened = store
        .key
        .open(
            actor.user.id,
            Some("42"),
            after.sealed_credentials().unwrap(),
        )
        .unwrap();
    assert_eq!(
        opened.redemption(),
        Some(
            "cookie_token_v2=v2_FRESH.token-AB_c%3D==; account_id_v2=42; account_mid_v2=fresh_mid_1"
        )
    );
    for code in ["COOKIECODE", "NOTFOUNDCODE"] {
        let row = redemption_ledger::Entity::find_by_id((uid, code.to_owned()))
            .one(&store.db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.state, "pending", "{code}");
    }
    // A Cookie that names cookie_token_v2 without account_id_v2 is refused and changes
    // nothing: the stored redemption token stays the fresh one.
    let missing_account = format!("{}; cookie_token_v2=v2_other", cookie("42"));
    assert!(matches!(
        store.submit(&actor, &missing_account).await,
        Err(Error::Invalid(_))
    ));
    let unchanged = row(&store, actor.user.id).await;
    assert_eq!(unchanged.credential_version, after.credential_version);
}

fn stoken_cookie(uid: &str) -> String {
    format!(
        "{}; stoken=v2_synthetic_stoken; mid=synthetic_mid",
        cookie(uid)
    )
}

#[tokio::test]
async fn an_stoken_follows_each_submitted_cookie_and_goes_with_the_cookie() {
    let fixture = TestDatabase::new().await;
    let (_, actor) = fixture.ready_admin().await;
    let store = CookieStore::for_test(fixture.db.clone(), key(), Mock::new("42"));
    // An stoken naming another account is refused before anything is stored.
    assert!(matches!(
        store
            .submit(&actor, &format!("{}; stuid=43", stoken_cookie("42")))
            .await,
        Err(Error::Invalid(_))
    ));
    store.submit(&actor, &stoken_cookie("42")).await.unwrap();
    assert!(row(&store, actor.user.id).await.renewal_credentials);
    store.verify(&actor).await.unwrap();
    let link = row(&store, actor.user.id).await;
    assert_eq!(link.auth_status, "verified");
    assert!(link.renewal_credentials);
    let opened = store
        .key
        .open(
            actor.user.id,
            Some("42"),
            link.sealed_credentials().unwrap(),
        )
        .unwrap();
    assert!(opened.has_renewal());
    // Reads never carry it.
    assert!(!opened.as_str().contains("stoken"));

    // A Cookie update without an stoken drops the stored one.
    store.submit(&actor, &cookie("42")).await.unwrap();
    let link = row(&store, actor.user.id).await;
    assert!(!link.renewal_credentials);
    let opened = store
        .key
        .open(
            actor.user.id,
            Some("42"),
            link.sealed_credentials().unwrap(),
        )
        .unwrap();
    assert!(!opened.has_renewal());

    // A refused stoken stays on record until new credentials are submitted.
    let mut refused = link.into_active_model();
    refused.renewal_rejected_at = Set(Some(Utc::now()));
    refused.update(&store.db).await.unwrap();
    store.verify(&actor).await.unwrap();
    assert!(
        row(&store, actor.user.id)
            .await
            .renewal_rejected_at
            .is_some()
    );
    store.submit(&actor, &stoken_cookie("42")).await.unwrap();
    let link = row(&store, actor.user.id).await;
    assert!(link.renewal_credentials);
    assert_eq!(link.renewal_rejected_at, None);

    // Removing the Cookie removes the stoken with it.
    store.remove_cookie(&actor).await.unwrap();
    let removed = row(&store, actor.user.id).await;
    assert!(!removed.renewal_credentials);
    assert_eq!(removed.renewal_rejected_at, None);
    assert_eq!(removed.encrypted_credentials, None);
}

#[tokio::test]
async fn verifying_rejected_stored_tokens_renews_them_once() {
    use super::test_support::{ScriptedGateway, stale_ltoken, stoken_link};
    let fixture = TestDatabase::new().await;
    let actor = crate::dashboard::codes::test_support::ready_user(&fixture.db, "owner").await;
    let key = key();
    let link = stoken_link(&fixture.db, &key, actor.user.id, "42", "cookie_invalid").await;
    let gateway = ScriptedGateway::default();
    gateway.reject(&stale_ltoken("42"));
    let store = CookieStore::for_test(fixture.db.clone(), key, gateway.clone());
    store.verify(&actor).await.unwrap();
    let after = row(&store, actor.user.id).await;
    assert_eq!(after.auth_status, "verified");
    assert_eq!(gateway.renewals.calls(), 1);
    assert!(after.credential_version > link.credential_version);
    let opened = store
        .key
        .open(
            actor.user.id,
            Some("42"),
            after.sealed_credentials().unwrap(),
        )
        .unwrap();
    assert!(opened.as_str().starts_with("ltoken_v2=v2_fresh-ltoken-1;"));
    assert!(opened.has_renewal());

    // Without a usable stoken the rejection is returned as before.
    let fixture = TestDatabase::new().await;
    let actor = crate::dashboard::codes::test_support::ready_user(&fixture.db, "owner").await;
    let key = self::key();
    stoken_link(&fixture.db, &key, actor.user.id, "42", "cookie_invalid").await;
    let gateway = ScriptedGateway::default();
    gateway.reject(&stale_ltoken("42"));
    gateway
        .renewals
        .push(Err(attoshoyodashboard::hoyolab::Error::Upstream {
            code: -100,
        }));
    let store = CookieStore::for_test(fixture.db.clone(), key, gateway.clone());
    assert!(matches!(
        store.verify(&actor).await,
        Err(Error::Upstream(_))
    ));
    let after = row(&store, actor.user.id).await;
    assert_eq!(after.auth_status, "cookie_invalid");
    assert!(after.renewal_rejected_at.is_some());
}
