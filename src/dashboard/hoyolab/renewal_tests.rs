//! The renewal service against a scripted HoYoLAB/HoYoverse and a real database.
use super::*;
use crate::dashboard::{
    codes::test_support::ready_user,
    db::entities::audit,
    hoyolab::{
        credentials::CookieKey,
        test_support::{ScriptedGateway, stale_ltoken, stoken_link},
    },
    test_support::TestDatabase,
};
use attoshoyodashboard::hoyolab::{Error as UpstreamError, RenewedTokens};
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, sea_query::Expr};
use std::sync::Arc;

fn key() -> Arc<CookieKey> {
    Arc::new(CookieKey::from_hex(&"11".repeat(32)).unwrap())
}

struct Fixture {
    db: TestDatabase,
    store: Arc<CookieStore<ScriptedGateway>>,
    gateway: ScriptedGateway,
    link: hoyolab_account::Model,
}

async fn fixture() -> Fixture {
    let db = TestDatabase::new().await;
    let owner = ready_user(&db.db, "owner").await.user.id;
    let key = key();
    let link = stoken_link(&db.db, &key, owner, "42", "verified").await;
    let gateway = ScriptedGateway::default();
    gateway.reject(&stale_ltoken("42"));
    let store = Arc::new(CookieStore::for_test(db.db.clone(), key, gateway.clone()));
    Fixture {
        db,
        store,
        gateway,
        link,
    }
}

impl Fixture {
    async fn row(&self) -> hoyolab_account::Model {
        hoyolab_account::Entity::find_by_id(self.link.id)
            .one(&self.db.db)
            .await
            .unwrap()
            .unwrap()
    }

    async fn stored(&self) -> Credentials {
        let row = self.row().await;
        self.store
            .key
            .open(
                row.owner_user_id,
                row.hoyolab_uid.as_deref(),
                row.sealed_credentials().unwrap(),
            )
            .unwrap()
    }

    fn count(&self, trigger: &str, outcome: &str) -> u64 {
        self.store
            .renewals
            .counts()
            .into_iter()
            .find(|(t, o, _)| *t == trigger && *o == outcome)
            .map(|(_, _, count)| count)
            .unwrap()
    }
}

async fn audits(db: &DatabaseConnection, action: &str) -> usize {
    audit::Entity::find()
        .filter(audit::Column::Action.eq(action))
        .all(db)
        .await
        .unwrap()
        .len()
}

#[tokio::test]
async fn a_renewal_reseals_fresh_tokens_after_an_identity_check_and_keeps_the_version() {
    let fixture = fixture().await;
    let stale = fixture.stored().await;
    let target = RenewalTarget::of(&fixture.link);
    let _operation = fixture.store.operations.acquire(target.owner).await;
    let fresh = fixture
        .store
        .renew(target, &stale, Trigger::Redemption)
        .await
        .expect("renewed");
    assert!(fresh.as_str().starts_with("ltoken_v2=v2_fresh-ltoken-1;"));
    assert!(
        fresh
            .redemption()
            .unwrap()
            .starts_with("cookie_token_v2=fresh-cookie-token-1;")
    );
    // The minted ltoken was checked against both identity endpoints before storing.
    assert_eq!(fixture.gateway.requests(), ["v2_fresh-ltoken-1"]);
    let row = fixture.row().await;
    assert_eq!(row.credential_version, fixture.link.credential_version);
    assert_eq!(row.auth_status, "verified");
    assert!(row.renewal_credentials && row.redemption_credentials);
    assert_eq!(row.renewal_rejected_at, None);
    assert!(
        row.renewed_at.is_some(),
        "the link tab shows the last renewal"
    );
    let stored = fixture.stored().await;
    assert!(stored.same_tokens(&fresh) && stored.has_renewal());
    assert_eq!(
        audits(&fixture.db.db, "hoyolab_credentials_renewed").await,
        1
    );
    assert_eq!(fixture.count("redemption", "renewed"), 1);
    assert_eq!(fixture.gateway.renewals.calls(), 1);

    // The same stale tokens rejected again (a concurrent request): the stored fresh ones
    // are reused without asking HoYoverse, and nothing is counted.
    let again = fixture
        .store
        .renew(target, &stale, Trigger::Read)
        .await
        .expect("fresh stored tokens");
    assert!(again.same_tokens(&fresh));
    assert_eq!(fixture.gateway.renewals.calls(), 1);
    assert_eq!(fixture.count("read", "renewed"), 0);
}

#[tokio::test]
async fn concurrent_rejections_of_one_owner_renew_once() {
    let fixture = fixture().await;
    let stale = fixture.stored().await;
    let target = RenewalTarget::of(&fixture.link);
    let mut tasks = Vec::new();
    for _ in 0..3 {
        let store = Arc::clone(&fixture.store);
        let stale = stale.clone();
        tasks.push(tokio::spawn(async move {
            let _operation = store.operations.acquire(target.owner).await;
            store
                .renew(target, &stale, Trigger::Read)
                .await
                .map(|fresh| fresh.as_str().to_owned())
        }));
    }
    let mut headers = Vec::new();
    for task in tasks {
        headers.push(task.await.unwrap().expect("renewed"));
    }
    assert!(headers.iter().all(|header| header == &headers[0]));
    assert_eq!(fixture.gateway.renewals.calls(), 1);
    assert_eq!(fixture.count("read", "renewed"), 1);
}

#[tokio::test]
async fn a_refused_stoken_is_dropped_and_not_tried_again() {
    let fixture = fixture().await;
    let stale = fixture.stored().await;
    let target = RenewalTarget::of(&fixture.link);
    fixture
        .gateway
        .renewals
        .push(Err(UpstreamError::Upstream { code: -100 }));
    assert!(
        fixture
            .store
            .renew(target, &stale, Trigger::Checkin)
            .await
            .is_none()
    );
    let row = fixture.row().await;
    assert!(!row.renewal_credentials);
    assert!(row.renewal_rejected_at.is_some());
    assert_eq!(row.credential_version, fixture.link.credential_version);
    // Only the stoken is gone: the (stale) tokens stay for the caller's usual handling.
    let stored = fixture.stored().await;
    assert!(!stored.has_renewal() && stored.same_tokens(&stale));
    assert_eq!(audits(&fixture.db.db, "hoyolab_stoken_rejected").await, 1);
    assert_eq!(fixture.count("checkin", "stoken_rejected"), 1);
    // The next rejection finds no stoken: no request, nothing counted.
    assert!(
        fixture
            .store
            .renew(target, &stale, Trigger::Checkin)
            .await
            .is_none()
    );
    assert_eq!(fixture.gateway.renewals.calls(), 1);
    assert_eq!(fixture.count("checkin", "stoken_rejected"), 1);
    assert_eq!(fixture.count("checkin", "failed"), 0);
}

#[tokio::test]
async fn tokens_of_another_account_are_never_stored() {
    let fixture = fixture().await;
    let stale = fixture.stored().await;
    fixture.gateway.renewals.identity_as("43");
    assert!(
        fixture
            .store
            .renew(RenewalTarget::of(&fixture.link), &stale, Trigger::Read)
            .await
            .is_none()
    );
    let stored = fixture.stored().await;
    assert!(stored.same_tokens(&stale));
    assert!(!stored.has_renewal());
    assert!(fixture.row().await.renewal_rejected_at.is_some());
    assert_eq!(fixture.count("read", "stoken_rejected"), 1);
}

#[tokio::test]
async fn other_failures_keep_the_stoken_for_the_next_rejection() {
    let fixture = fixture().await;
    let stale = fixture.stored().await;
    let target = RenewalTarget::of(&fixture.link);
    for answer in [
        Err(UpstreamError::Network),
        Err(UpstreamError::Upstream { code: -3101 }),
        Err(UpstreamError::InvalidEnvelope),
        // A minted token that cannot be a Cookie value.
        Ok(RenewedTokens {
            ltoken_v2: "bad;token".into(),
            cookie_token_v2: "fresh".into(),
        }),
    ] {
        fixture.gateway.renewals.push(answer);
        assert!(
            fixture
                .store
                .renew(target, &stale, Trigger::Read)
                .await
                .is_none()
        );
    }
    // Minted tokens that HoYoLAB itself rejects at the identity check.
    fixture.gateway.reject("v2_fresh-ltoken-5");
    assert!(
        fixture
            .store
            .renew(target, &stale, Trigger::Read)
            .await
            .is_none()
    );
    let row = fixture.row().await;
    assert!(row.renewal_credentials);
    assert_eq!(row.renewal_rejected_at, None);
    assert!(fixture.stored().await.same_tokens(&stale));
    assert_eq!(fixture.count("read", "failed"), 5);
    assert_eq!(fixture.count("read", "renewed"), 0);
}

#[tokio::test]
async fn only_the_same_verified_binding_of_a_ready_user_is_renewed() {
    let fixture = fixture().await;
    let stale = fixture.stored().await;
    let target = RenewalTarget::of(&fixture.link);
    // A request planned with an older Cookie version.
    let older = RenewalTarget {
        credential_version: target.credential_version - 1,
        ..target
    };
    assert!(
        fixture
            .store
            .renew(older, &stale, Trigger::Redemption)
            .await
            .is_none()
    );
    // Another link id.
    let other = RenewalTarget {
        link: Uuid::new_v4(),
        ..target
    };
    assert!(
        fixture
            .store
            .renew(other, &stale, Trigger::Redemption)
            .await
            .is_none()
    );
    // A disabled user.
    crate::dashboard::db::entities::user::Entity::update_many()
        .col_expr(
            crate::dashboard::db::entities::user::Column::Active,
            Expr::value(false),
        )
        .exec(&fixture.db.db)
        .await
        .unwrap();
    assert!(
        fixture
            .store
            .renew(target, &stale, Trigger::Redemption)
            .await
            .is_none()
    );
    assert_eq!(fixture.gateway.renewals.calls(), 0);
    assert!(
        fixture
            .store
            .renewals
            .counts()
            .iter()
            .all(|(_, _, count)| *count == 0)
    );
}

#[tokio::test]
async fn a_link_without_stoken_is_not_renewed_and_not_counted() {
    let fixture = fixture().await;
    let stale = fixture.stored().await;
    let plain = stale.without_renewal();
    let row = fixture.row().await;
    let mut active: hoyolab_account::ActiveModel = row.into();
    active.encrypted_credentials = Set(Some(
        fixture
            .store
            .key
            .seal(fixture.link.owner_user_id, Some("42"), &plain)
            .unwrap(),
    ));
    active.renewal_credentials = Set(false);
    active.update(&fixture.db.db).await.unwrap();
    assert!(
        fixture
            .store
            .renew(RenewalTarget::of(&fixture.link), &plain, Trigger::Read)
            .await
            .is_none()
    );
    assert_eq!(fixture.gateway.renewals.calls(), 0);
    assert_eq!(fixture.count("read", "failed"), 0);
}

#[tokio::test]
async fn a_rejected_read_is_renewed_and_asked_once_more() {
    let fixture = fixture().await;
    let mut cookie = fixture.stored().await;
    let target = RenewalTarget::of(&fixture.link);
    let gateway = fixture.gateway.clone();
    let result = fixture
        .store
        .renewing(target, &mut cookie, Trigger::Read, |cookie| {
            let gateway = gateway.clone();
            async move { gateway.roles(&cookie).await }
        })
        .await;
    assert!(result.is_ok());
    assert!(cookie.as_str().starts_with("ltoken_v2=v2_fresh-ltoken-1;"));
    // Rejected read, identity check of the minted token, the read again.
    assert_eq!(
        fixture.gateway.requests(),
        [
            stale_ltoken("42"),
            "v2_fresh-ltoken-1".into(),
            "v2_fresh-ltoken-1".into()
        ]
    );

    // Fresh tokens rejected too: one more renewal is not tried for the same read.
    let fixture = self::fixture().await;
    fixture.gateway.reject("v2_fresh-ltoken-1");
    fixture.gateway.renewals.identity_as("42");
    let mut cookie = fixture.stored().await;
    let gateway = fixture.gateway.clone();
    let result = fixture
        .store
        .renewing(
            RenewalTarget::of(&fixture.link),
            &mut cookie,
            Trigger::Read,
            |cookie| {
                let gateway = gateway.clone();
                async move { gateway.roles(&cookie).await }
            },
        )
        .await;
    assert_eq!(result.err(), Some(UpstreamError::Upstream { code: -100 }));
    assert_eq!(fixture.gateway.renewals.calls(), 1);
}
