//! Code redemption with token renewal: a rejected token renews once and the same code is
//! resent once through the normal admission; anything else pauses exactly as before.
use super::*;
use crate::dashboard::{
    codes::test_support::{MockRedeem, answer, fast_tuning, game, ready_user, test_key},
    db::entities::{
        app_device, app_notification, hoyolab_account, redemption_code, redemption_code_setting,
        redemption_ledger,
    },
    hoyolab::test_support::{ScriptedGateway, stoken_link},
    test_support::TestDatabase,
};
use attoshoyodashboard::hoyolab::Error as UpstreamError;
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};

struct Fixture {
    db: TestDatabase,
    redeem: MockRedeem,
    upstream: ScriptedGateway,
    redeemer: Arc<Redeemer<MockRedeem, ScriptedGateway>>,
    owner: Uuid,
    link: Uuid,
    account: Uuid,
}

/// One user with an app inbox, a verified link sealed with an stoken, one Genshin UID in
/// `auto` and the listed `codes`.
async fn fixture(codes: &[&str]) -> Fixture {
    fixture_with(codes, fast_tuning()).await
}

async fn fixture_with(codes: &[&str], tuning: RedeemTuning) -> Fixture {
    let db = TestDatabase::new().await;
    let owner = ready_user(&db.db, "owner").await.user.id;
    app_device::ActiveModel {
        id: Set(Uuid::new_v4()),
        user_id: Set(owner),
        created_at: Set(Utc::now()),
        last_seen_at: Set(Utc::now()),
        push_subscription: Set(None),
        ..Default::default()
    }
    .insert(&db.db)
    .await
    .unwrap();
    let key = Arc::new(test_key());
    let link = stoken_link(&db.db, &key, owner, "100000001", "verified")
        .await
        .id;
    let account = game(&db.db, link, "genshin", "800000001").await;
    redemption_code_setting::ActiveModel {
        game_account_id: Set(account),
        mode: Set("auto".to_owned()),
        enabled_at: Set(Some(Utc::now())),
        updated_at: Set(Utc::now()),
    }
    .insert(&db.db)
    .await
    .unwrap();
    for (index, code) in codes.iter().enumerate() {
        let seen = Utc::now() - chrono::Duration::hours(100 - index as i64);
        redemption_code::ActiveModel {
            id: Set(Uuid::new_v4()),
            game_kind: Set("genshin".to_owned()),
            code: Set((*code).to_owned()),
            rewards: Set(String::new()),
            first_seen_at: Set(seen),
            last_seen_at: Set(seen),
            listed: Set(true),
            seeded: Set(false),
        }
        .insert(&db.db)
        .await
        .unwrap();
    }
    let upstream = ScriptedGateway::default();
    let store = Arc::new(CookieStore::for_test(db.db.clone(), key, upstream.clone()));
    let notifications = Arc::new(Notifications::new(
        db.db.clone(),
        None,
        "https://ahd.example.test",
    ));
    let redeem = MockRedeem::new();
    let redeemer = Arc::new(Redeemer::with(store, redeem.clone(), notifications, tuning));
    Fixture {
        db,
        redeem,
        upstream,
        redeemer,
        owner,
        link,
        account,
    }
}

impl Fixture {
    async fn row(&self, code: &str) -> redemption_ledger::Model {
        redemption_ledger::Entity::find_by_id((self.account, code.to_owned()))
            .one(&self.db.db)
            .await
            .unwrap()
            .unwrap()
    }

    async fn link(&self) -> hoyolab_account::Model {
        hoyolab_account::Entity::find_by_id(self.link)
            .one(&self.db.db)
            .await
            .unwrap()
            .unwrap()
    }

    /// The redemption Cookie of every request, in order.
    fn cookies(&self) -> Vec<String> {
        self.redeem
            .sent()
            .into_iter()
            .map(|sent| sent.cookie)
            .collect()
    }

    fn renewals(&self, outcome: &str) -> u64 {
        self.redeemer
            .store
            .renewals
            .counts()
            .into_iter()
            .find(|(trigger, o, _)| *trigger == "redemption" && *o == outcome)
            .unwrap()
            .2
    }
}

async fn inbox(db: &DatabaseConnection, owner: Uuid) -> Vec<(String, String)> {
    app_notification::Entity::find()
        .filter(app_notification::Column::UserId.eq(owner))
        .all(db)
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.kind, row.body))
        .collect()
}

#[tokio::test]
async fn a_rejected_token_is_renewed_and_the_same_code_resent_once() {
    let fixture = fixture(&["RENEWCODE", "NEXTCODE"]).await;
    fixture.redeem.script("RENEWCODE", [answer(-1071)]);
    let run = fixture.redeemer.run_owner(fixture.owner).await.unwrap();
    assert_eq!((run.posts, run.redeemed, run.action), (3, 2, None));
    assert_eq!(
        fixture.redeem.codes(),
        ["RENEWCODE", "RENEWCODE", "NEXTCODE"]
    );
    let cookies = fixture.cookies();
    assert!(cookies[0].starts_with("cookie_token_v2=stale-cookie-token-100000001;"));
    // The resend and every later request carry the minted token.
    assert!(cookies[1].starts_with("cookie_token_v2=fresh-cookie-token-1;"));
    assert_eq!(cookies[2], cookies[1]);
    // The resent row went through admission again: two POSTs, the final answer kept.
    let row = fixture.row("RENEWCODE").await;
    assert_eq!(
        (row.state.as_str(), row.posts, row.retcode),
        ("redeemed", 2, Some(0))
    );
    let link = fixture.link().await;
    assert_eq!(link.redemption_action, None);
    assert_eq!(link.credential_version, 1);
    assert_eq!(fixture.renewals("renewed"), 1);
    assert_eq!(fixture.upstream.renewals.calls(), 1);
    // The rejected answer is still counted as one.
    let answers = fixture.redeemer.stats.answers();
    assert!(
        answers.contains(&("genshin", "cookie_invalid", 1)),
        "{answers:?}"
    );
    assert!(answers.contains(&("genshin", "redeemed", 2)), "{answers:?}");
    let kinds: Vec<_> = inbox(&fixture.db.db, fixture.owner)
        .await
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(kinds, ["code_redeemed"]);
}

#[tokio::test]
async fn a_second_rejection_pauses_as_before_without_another_renewal() {
    let fixture = fixture(&["RENEWCODE"]).await;
    fixture
        .redeem
        .script("RENEWCODE", [answer(-1071), answer(-100)]);
    let run = fixture.redeemer.run_owner(fixture.owner).await.unwrap();
    assert_eq!((run.posts, run.redeemed), (2, 0));
    assert_eq!(run.action, Some("cookie_invalid"));
    let row = fixture.row("RENEWCODE").await;
    assert_eq!(
        (row.state.as_str(), row.posts, row.retcode),
        ("cookie_invalid", 2, Some(-100))
    );
    assert_eq!(
        fixture.link().await.redemption_action.as_deref(),
        Some("cookie_invalid")
    );
    assert_eq!(fixture.upstream.renewals.calls(), 1);
    let notices = inbox(&fixture.db.db, fixture.owner).await;
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].0, "code_action_required");
    assert!(notices[0].1.contains("cookie_token_v2"), "{}", notices[0].1);
}

#[tokio::test]
async fn a_failed_renewal_pauses_as_before() {
    let fixture = fixture(&["RENEWCODE", "NEXTCODE"]).await;
    fixture.redeem.script("RENEWCODE", [answer(-1071)]);
    fixture.upstream.renewals.push(Err(UpstreamError::Network));
    let run = fixture.redeemer.run_owner(fixture.owner).await.unwrap();
    assert_eq!((run.posts, run.action), (1, Some("cookie_invalid")));
    assert_eq!(fixture.redeem.codes(), ["RENEWCODE"]);
    let row = fixture.row("RENEWCODE").await;
    assert_eq!((row.state.as_str(), row.posts), ("cookie_invalid", 1));
    let link = fixture.link().await;
    assert_eq!(link.redemption_action.as_deref(), Some("cookie_invalid"));
    // The stoken stays for the next rejection.
    assert!(link.renewal_credentials);
    assert_eq!(fixture.renewals("failed"), 1);
    let notices = inbox(&fixture.db.db, fixture.owner).await;
    assert!(notices[0].1.contains("cookie_token_v2"), "{}", notices[0].1);
    assert!(!notices[0].1.contains("stoken"), "{}", notices[0].1);
}

#[tokio::test]
async fn a_refused_stoken_pauses_and_asks_for_a_new_hoyoverse_login() {
    let fixture = fixture(&["RENEWCODE"]).await;
    fixture.redeem.script("RENEWCODE", [answer(-1071)]);
    fixture
        .upstream
        .renewals
        .push(Err(UpstreamError::Upstream { code: -100 }));
    let run = fixture.redeemer.run_owner(fixture.owner).await.unwrap();
    assert_eq!((run.posts, run.action), (1, Some("cookie_invalid")));
    let link = fixture.link().await;
    assert!(!link.renewal_credentials);
    assert!(link.renewal_rejected_at.is_some());
    assert_eq!(fixture.renewals("stoken_rejected"), 1);
    let notices = inbox(&fixture.db.db, fixture.owner).await;
    assert_eq!(notices[0].0, "code_action_required");
    assert!(notices[0].1.contains("HoYoverse"), "{}", notices[0].1);
    assert!(notices[0].1.contains("stoken"), "{}", notices[0].1);
}

#[tokio::test]
async fn the_single_resend_is_not_held_back_by_the_request_cap() {
    let tuning = RedeemTuning {
        max_posts: 1,
        ..fast_tuning()
    };
    let fixture = fixture_with(&["RENEWCODE", "NEXTCODE"], tuning).await;
    fixture.redeem.script("RENEWCODE", [answer(-1071)]);
    let run = fixture.redeemer.run_owner(fixture.owner).await.unwrap();
    // The rejected request and its resend; the next code waits for the next run.
    assert_eq!((run.posts, run.redeemed, run.action), (2, 1, None));
    assert_eq!(fixture.redeem.codes(), ["RENEWCODE", "RENEWCODE"]);
    assert_eq!(fixture.row("RENEWCODE").await.state, "redeemed");
    assert_eq!(fixture.upstream.renewals.calls(), 1);
}
