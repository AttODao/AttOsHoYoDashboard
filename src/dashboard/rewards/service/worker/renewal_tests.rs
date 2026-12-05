//! The daily check-in with token renewal: a rejected GET before any POST renews and asks
//! once more; a rejected POST only renews (the guard keeps it from being sent again).
use super::super::test_support::{MockGateway, key, ready_identity, service, setting};
use crate::dashboard::{
    db::entities::{hoyolab_account, reward_guard, reward_run},
    hoyolab::{
        gateway::{DailyState, SignState},
        test_support::{stale_ltoken, stoken_link},
    },
    test_support::TestDatabase,
};
use attoshoyodashboard::hoyolab::Error as UpstreamError;
use sea_orm::EntityTrait;

fn daily(is_sign: bool) -> Result<DailyState, UpstreamError> {
    Ok(DailyState {
        is_sign,
        total_sign_day: 3,
    })
}

const REJECTED: Result<DailyState, UpstreamError> = Err(UpstreamError::Upstream { code: -100 });

fn stale(kind: &str) -> String {
    format!(
        "{kind}:ltoken_v2={}; ltuid_v2=42; ltmid_v2=synthetic_mid",
        stale_ltoken("42")
    )
}

fn fresh(kind: &str) -> String {
    format!("{kind}:ltoken_v2=v2_fresh-ltoken-1; ltuid_v2=42; ltmid_v2=synthetic_mid")
}

async fn link_status(db: &sea_orm::DatabaseConnection, id: uuid::Uuid) -> hoyolab_account::Model {
    hoyolab_account::Entity::find_by_id(id)
        .one(db)
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn a_rejected_get_before_the_post_is_renewed_and_the_claim_goes_on() {
    let fixture = TestDatabase::new().await;
    let actor = ready_identity(&fixture.db, "owner").await;
    let key = key();
    let link = stoken_link(&fixture.db, &key, actor.user.id, "42", "verified").await;
    let setting = setting(&fixture.db, link.id, "genshin", true).await;
    let gateway = MockGateway::new(
        [REJECTED, daily(false), daily(true)],
        [Ok(SignState {
            requires_verification: None,
        })],
    );
    let rewards = service(fixture.db.clone(), key, gateway.clone());
    let run = rewards.enqueue(&actor, setting.id).await.unwrap();
    rewards.tick().await.unwrap();
    let run = reward_run::Entity::find_by_id(run.id)
        .one(&fixture.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(run.state, "success");
    assert_eq!(
        gateway.requests(),
        [
            stale("daily"),
            fresh("daily"),
            fresh("sign"),
            fresh("daily")
        ]
    );
    assert_eq!(gateway.renewals.calls(), 1);
    let link = link_status(&fixture.db, link.id).await;
    assert_eq!(link.auth_status, "verified");
    assert_eq!(link.credential_version, 1);
    let counts = rewards.store.renewals.counts();
    assert!(counts.contains(&("checkin", "renewed", 1)), "{counts:?}");
}

#[tokio::test]
async fn a_rejected_post_is_never_sent_again_but_the_tokens_are_renewed() {
    let fixture = TestDatabase::new().await;
    let actor = ready_identity(&fixture.db, "owner").await;
    let key = key();
    let link = stoken_link(&fixture.db, &key, actor.user.id, "42", "verified").await;
    let setting = setting(&fixture.db, link.id, "genshin", true).await;
    let gateway = MockGateway::new(
        // Before the POST, the confirming GET after it, and the next run's confirmation.
        [daily(false), daily(false), daily(true)],
        [Err(UpstreamError::Upstream { code: -100 })],
    );
    let rewards = service(fixture.db.clone(), key, gateway.clone());
    let run = rewards.enqueue(&actor, setting.id).await.unwrap();
    rewards.tick().await.unwrap();
    let run = reward_run::Entity::find_by_id(run.id)
        .one(&fixture.db)
        .await
        .unwrap()
        .unwrap();
    // The POST may have happened: unknown, the guard stays, the link keeps working.
    assert_eq!(
        (run.state.as_str(), run.send_state.as_str()),
        ("unknown", "may_have_sent")
    );
    assert!(
        reward_guard::Entity::find_by_id(setting.id)
            .one(&fixture.db)
            .await
            .unwrap()
            .unwrap()
            .post_may_have_happened
    );
    assert_eq!(
        link_status(&fixture.db, link.id).await.auth_status,
        "verified"
    );
    assert_eq!(
        gateway.requests(),
        [stale("daily"), stale("sign"), fresh("daily")]
    );
    // The next run the same reward day only confirms, with the fresh tokens.
    let next = rewards.enqueue(&actor, setting.id).await.unwrap();
    rewards.tick().await.unwrap();
    let next = reward_run::Entity::find_by_id(next.id)
        .one(&fixture.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(next.state, "success");
    assert_eq!(gateway.sign_calls(), 1);
    assert_eq!(gateway.renewals.calls(), 1);
}

#[tokio::test]
async fn a_failed_renewal_stops_the_run_and_marks_the_link_as_before() {
    let fixture = TestDatabase::new().await;
    let actor = ready_identity(&fixture.db, "owner").await;
    let key = key();
    let link = stoken_link(&fixture.db, &key, actor.user.id, "42", "verified").await;
    let setting = setting(&fixture.db, link.id, "starrail", true).await;
    let gateway = MockGateway::new([REJECTED], Vec::new());
    gateway.renewals.push(Err(UpstreamError::Network));
    let rewards = service(fixture.db.clone(), key, gateway.clone());
    let run = rewards.enqueue(&actor, setting.id).await.unwrap();
    rewards.tick().await.unwrap();
    let run = reward_run::Entity::find_by_id(run.id)
        .one(&fixture.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (run.state.as_str(), run.send_state.as_str()),
        ("stopped", "not_sent")
    );
    assert_eq!(gateway.sign_calls(), 0);
    let link = link_status(&fixture.db, link.id).await;
    assert_eq!(link.auth_status, "cookie_invalid");
    assert!(link.renewal_credentials);
    let counts = rewards.store.renewals.counts();
    assert!(counts.contains(&("checkin", "failed", 1)), "{counts:?}");
}

#[tokio::test]
async fn a_rejected_post_whose_fresh_confirmation_is_rejected_too_stops_as_before() {
    let fixture = TestDatabase::new().await;
    let actor = ready_identity(&fixture.db, "owner").await;
    let key = key();
    let link = stoken_link(&fixture.db, &key, actor.user.id, "42", "verified").await;
    let setting = setting(&fixture.db, link.id, "genshin", true).await;
    let gateway = MockGateway::new(
        [daily(false), REJECTED],
        [Err(UpstreamError::Upstream { code: -100 })],
    );
    let rewards = service(fixture.db.clone(), key, gateway.clone());
    let run = rewards.enqueue(&actor, setting.id).await.unwrap();
    rewards.tick().await.unwrap();
    let run = reward_run::Entity::find_by_id(run.id)
        .one(&fixture.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (run.state.as_str(), run.send_state.as_str()),
        ("stopped", "may_have_sent")
    );
    assert_eq!(
        link_status(&fixture.db, link.id).await.auth_status,
        "cookie_invalid"
    );
    assert_eq!(gateway.sign_calls(), 1);
    assert_eq!(gateway.renewals.calls(), 1);
}
