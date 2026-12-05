//! Reads with token renewal: a rejected status, calendar or endgame read renews the tokens
//! from the stored stoken and asks once more; only a failed renewal marks the link
//! `cookie_invalid`, as before.
use super::{service::Games, service_tests::game};
use crate::dashboard::{
    codes::test_support::{ready_user, test_key},
    db::entities::hoyolab_account,
    hoyolab::{
        store::CookieStore,
        test_support::{ScriptedGateway, stale_ltoken, stoken_link},
    },
    test_support::TestDatabase,
};
use attoshoyodashboard::hoyolab::Error as UpstreamError;
use sea_orm::EntityTrait;
use std::sync::Arc;

struct Fixture {
    db: TestDatabase,
    games: Games<ScriptedGateway>,
    upstream: ScriptedGateway,
    actor: crate::dashboard::auth::sessions::Identity,
    link: hoyolab_account::Model,
    account: uuid::Uuid,
}

async fn fixture(kind: &str) -> Fixture {
    let db = TestDatabase::new().await;
    let actor = ready_user(&db.db, "owner").await;
    let key = Arc::new(test_key());
    let link = stoken_link(&db.db, &key, actor.user.id, "42", "verified").await;
    let account = game(&db.db, link.id, kind, "800000001", true, true)
        .await
        .id;
    let upstream = ScriptedGateway::default();
    upstream.reject(&stale_ltoken("42"));
    let games = Games::new(Arc::new(CookieStore::for_test(
        db.db.clone(),
        key,
        upstream.clone(),
    )));
    Fixture {
        db,
        games,
        upstream,
        actor,
        link,
        account,
    }
}

impl Fixture {
    async fn status(&self) -> String {
        hoyolab_account::Entity::find_by_id(self.link.id)
            .one(&self.db.db)
            .await
            .unwrap()
            .unwrap()
            .auth_status
    }
}

#[tokio::test]
async fn a_rejected_status_read_is_renewed_and_answered() {
    let fixture = fixture("genshin").await;
    let status = fixture
        .games
        .status(&fixture.actor, fixture.account)
        .await
        .unwrap();
    assert_eq!(status.error_code, None);
    assert!(!status.stale);
    assert!(status.payload.is_some());
    // The rejected read, the identity check of the minted token, the read again.
    assert_eq!(
        fixture.upstream.requests(),
        [
            stale_ltoken("42"),
            "v2_fresh-ltoken-1".into(),
            "v2_fresh-ltoken-1".into()
        ]
    );
    assert_eq!(fixture.status().await, "verified");
    assert_eq!(fixture.upstream.renewals.calls(), 1);
}

#[tokio::test]
async fn calendar_and_endgame_reads_renew_once_and_use_the_fresh_tokens() {
    let fixture = fixture("genshin").await;
    let calendar = fixture
        .games
        .calendar(&fixture.actor, fixture.account)
        .await
        .unwrap();
    assert_eq!(calendar.error_code, None);
    let challenges = fixture
        .games
        .challenges(&fixture.actor, fixture.account)
        .await
        .unwrap();
    assert_eq!(challenges.error_code, None);
    assert_eq!(fixture.upstream.renewals.calls(), 1);
    // After the renewal no request carries the stale token again.
    let requests = fixture.upstream.requests();
    assert_eq!(requests[0], stale_ltoken("42"));
    assert!(
        requests[1..]
            .iter()
            .all(|token| token == "v2_fresh-ltoken-1")
    );
    assert_eq!(fixture.status().await, "verified");
}

#[tokio::test]
async fn a_failed_renewal_marks_the_link_as_before() {
    let fixture = fixture("starrail").await;
    fixture
        .upstream
        .renewals
        .push(Err(UpstreamError::Upstream { code: -100 }));
    let status = fixture
        .games
        .status(&fixture.actor, fixture.account)
        .await
        .unwrap();
    assert_eq!(status.error_code.as_deref(), Some("upstream:-100"));
    assert!(status.stale);
    assert_eq!(fixture.status().await, "cookie_invalid");
    assert_eq!(fixture.upstream.requests(), [stale_ltoken("42")]);
    let row = hoyolab_account::Entity::find_by_id(fixture.link.id)
        .one(&fixture.db.db)
        .await
        .unwrap()
        .unwrap();
    assert!(!row.renewal_credentials);
    assert!(row.renewal_rejected_at.is_some());
}
