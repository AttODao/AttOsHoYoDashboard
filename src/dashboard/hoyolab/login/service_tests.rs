//! The login service against a scripted HoYoverse, a stand-in HoYoLAB and a real database.
use super::*;
use crate::dashboard::{
    auth::sessions::Credential,
    codes::test_support::{game, ready_user, test_key},
    db::entities::{audit, game_account, hoyolab_account, redemption_ledger},
    hoyolab::{
        login::{
            limits,
            outcome::{Linked, LoginError},
            test_support::{
                Hoyolab, ScriptedLogin, Sent, logged_in, ticket, upstream, v3_captcha, v3_result,
                v4_captcha,
            },
        },
        test_support::stoken_link,
    },
    test_support::TestDatabase,
};
use attoshoyodashboard::hoyolab::{EmailAnswer, LoginAnswer};
use chrono::Utc;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter, Set};

struct Fixture {
    db: TestDatabase,
    actor: Identity,
    hoyoverse: ScriptedLogin,
    hoyolab: Hoyolab,
    logins: Logins<ScriptedLogin, Hoyolab>,
}

async fn fixture_with_ttl(ttl: Duration) -> Fixture {
    let db = TestDatabase::new().await;
    let actor = ready_user(&db.db, "owner").await;
    let hoyoverse = ScriptedLogin::default();
    let hoyolab = Hoyolab::default();
    let store = Arc::new(CookieStore::for_test(
        db.db.clone(),
        Arc::new(test_key()),
        hoyolab.clone(),
    ));
    let logins = Logins::with_ttl(store, hoyoverse.clone(), ttl);
    Fixture {
        db,
        actor,
        hoyoverse,
        hoyolab,
        logins,
    }
}

async fn fixture() -> Fixture {
    fixture_with_ttl(ATTEMPT_TTL).await
}

fn password() -> Zeroizing<String> {
    Zeroizing::new("synthetic-password".to_owned())
}

impl Fixture {
    async fn start(&self) -> std::result::Result<Progress, Failure> {
        self.logins
            .start(&self.actor, " Someone@Example.test ", password())
            .await
    }

    async fn link(&self) -> Option<hoyolab_account::Model> {
        hoyolab_account::Entity::find()
            .filter(hoyolab_account::Column::OwnerUserId.eq(self.actor.user.id))
            .one(&self.db.db)
            .await
            .unwrap()
    }

    fn count(&self, outcome: &str) -> u64 {
        self.logins
            .stats
            .outcomes()
            .into_iter()
            .find(|(label, _)| *label == outcome)
            .unwrap()
            .1
    }

    fn holding(&self) -> usize {
        self.logins.attempts.holding()
    }
}

fn waiting(result: std::result::Result<Progress, Failure>) -> AttemptView {
    match result {
        Ok(Progress::Waiting(view)) => *view,
        other => panic!("waiting expected, got {other:?}"),
    }
}

fn failed(result: std::result::Result<Progress, Failure>) -> Failure {
    match result {
        Err(failure) => failure,
        other => panic!("failure expected, got {other:?}"),
    }
}

#[tokio::test]
async fn an_unlinked_user_links_through_captcha_and_email_code() {
    let f = fixture().await;
    assert_eq!(f.logins.view(&f.actor).await.unwrap().state, "none");
    f.hoyoverse
        .login(Ok(LoginAnswer::Captcha(v3_captcha("s1"))))
        .login(Ok(LoginAnswer::Email(ticket())))
        .login(Ok(logged_in("42")));
    f.hoyoverse.verify(Err(upstream(-3205))).verify(Ok(()));

    let view = waiting(f.start().await);
    assert_eq!(view.state, "captcha_required");
    assert_eq!(view.captcha_for, Some("login"));
    assert_eq!(view.email_hint.as_deref(), Some("S***@Example.test"));
    let captcha = view.captcha.clone().unwrap();
    assert_eq!((captcha.version, captcha.session_id.as_str()), (3, "s1"));
    assert_eq!(captcha.api_server, "api-na.geetest.com");
    assert_eq!(f.logins.view(&f.actor).await.unwrap(), view);
    assert_eq!(f.holding(), 1);

    let view = waiting(f.logins.solve_captcha(&f.actor, v3_result("s1")).await);
    assert_eq!(view.state, "email_code_required");
    assert_eq!(view.code_attempts_left, Some(MAX_CODES));
    assert!(view.resend_available_at.is_some_and(|at| at > Utc::now()));

    let failure = failed(f.logins.submit_code(&f.actor, "000000").await);
    assert!(matches!(failure.error, LoginError::CodeWrong));
    let kept = failure.attempt.unwrap();
    assert_eq!(kept.code_attempts_left, Some(MAX_CODES - 1));

    let Ok(Progress::Linked(linked)) = f.logins.submit_code(&f.actor, " 123456 ").await else {
        panic!("linked expected");
    };
    assert_eq!(
        linked,
        Linked {
            hoyolab_uid: "42".into(),
            newly_linked: true,
            redemption_due: false,
        }
    );
    // The encrypted login is gone with the attempt.
    assert_eq!(f.holding(), 0);
    assert_eq!(f.logins.view(&f.actor).await.unwrap().state, "none");
    // The link is verified, carries the stoken and the minted tokens, and its roles synced.
    let row = f.link().await.unwrap();
    assert_eq!(row.auth_status, "verified");
    assert_eq!(row.hoyolab_uid.as_deref(), Some("42"));
    assert!(row.renewal_credentials && row.redemption_credentials);
    let stored = f
        .logins
        .store
        .key
        .open(
            f.actor.user.id,
            Some("42"),
            row.sealed_credentials().unwrap(),
        )
        .unwrap();
    assert_eq!(
        stored.as_str(),
        "ltoken_v2=v2_minted-ltoken-42; ltuid_v2=42; ltmid_v2=synthetic_login_mid"
    );
    let renewal = stored.renewal_credentials().unwrap();
    assert_eq!(renewal.stoken, "v2_synthetic-login-stoken-42");
    let roles = game_account::Entity::find()
        .filter(game_account::Column::HoyolabAccountId.eq(row.id))
        .all(&f.db.db)
        .await
        .unwrap();
    assert_eq!(roles.len(), 1);
    // The minted ltoken passed both identity endpoints and the role read.
    assert_eq!(f.hoyolab.checked.lock().unwrap().len(), 2);
    // One stable device id for every login of the user; no request carried the password.
    let device = f.logins.device_id(f.actor.user.id).unwrap();
    assert_eq!(
        f.hoyoverse.sent(),
        vec![
            Sent::Login(device.clone(), "none"),
            Sent::Login(device.clone(), "captcha"),
            Sent::VerifyEmail("000000".into()),
            Sent::VerifyEmail("123456".into()),
            Sent::Login(device, "ticket"),
            Sent::Mint { aid: "42".into() },
        ]
    );
    let audits = audit::Entity::find()
        .filter(audit::Column::Action.eq("hoyolab_hoyoverse_login"))
        .all(&f.db.db)
        .await
        .unwrap();
    assert_eq!(audits.len(), 1);
    for (outcome, count) in [
        ("captcha_required", 1),
        ("email_required", 1),
        ("failed", 1),
        ("linked", 1),
        ("wrong_credentials", 0),
        ("mismatch", 0),
        ("rate_limited", 0),
    ] {
        assert_eq!(f.count(outcome), count, "{outcome}");
    }
}

#[tokio::test]
async fn a_failed_identity_check_leaves_no_link_and_no_stoken() {
    let f = fixture().await;
    *f.hoyolab.identity.lock().unwrap() = Some("99".into());
    f.hoyoverse.login(Ok(logged_in("42")));
    let failure = failed(f.start().await);
    assert!(matches!(failure.error, LoginError::Unknown));
    assert!(failure.attempt.is_none());
    assert!(f.link().await.is_none());
    assert_eq!(f.holding(), 0);
    // An unreachable HoYoLAB during the check: the same, reported as unreachable.
    *f.hoyolab.identity.lock().unwrap() = None;
    *f.hoyolab.failure.lock().unwrap() = Some(attoshoyodashboard::hoyolab::Error::Network);
    f.hoyoverse.login(Ok(logged_in("42")));
    assert!(matches!(
        failed(f.start().await).error,
        LoginError::Unreachable
    ));
    assert!(f.link().await.is_none());
    // A refused mint stores nothing either.
    *f.hoyolab.failure.lock().unwrap() = None;
    f.hoyoverse
        .login(Ok(logged_in("42")))
        .mint(Err(upstream(-100)));
    assert!(matches!(failed(f.start().await).error, LoginError::Unknown));
    assert!(f.link().await.is_none());
    assert_eq!(f.count("failed"), 3);
    assert!(f.logins.stats.retcodes().contains(&("mint", -100, 1)));
}

#[tokio::test]
async fn another_account_than_the_linked_one_is_refused_before_minting() {
    let f = fixture().await;
    let link = stoken_link(&f.db.db, &test_key(), f.actor.user.id, "42", "verified").await;
    f.hoyoverse.login(Ok(logged_in("77")));
    let failure = failed(f.start().await);
    let LoginError::Mismatch {
        linked_uid,
        login_uid,
    } = failure.error
    else {
        panic!("mismatch expected");
    };
    assert_eq!((linked_uid.as_str(), login_uid.as_str()), ("42", "77"));
    assert!(
        !f.hoyoverse
            .sent()
            .iter()
            .any(|sent| matches!(sent, Sent::Mint { .. }))
    );
    let after = f.link().await.unwrap();
    assert_eq!(after.encrypted_credentials, link.encrypted_credentials);
    assert_eq!(after.credential_version, link.credential_version);
    assert_eq!(f.count("mismatch"), 1);
    assert_eq!(f.holding(), 0);
}

#[tokio::test]
async fn a_login_ends_a_cookie_pause_like_a_cookie_re_registration() {
    let f = fixture().await;
    let link = stoken_link(
        &f.db.db,
        &test_key(),
        f.actor.user.id,
        "42",
        "cookie_invalid",
    )
    .await;
    let account = game(&f.db.db, link.id, "genshin", "800000001").await;
    // HoYoverse refused the old stoken and redemption paused for the owner's action.
    let mut paused = link.clone().into_active_model();
    paused.redemption_action = Set(Some("cookie_invalid".to_owned()));
    paused.redemption_action_at = Set(Some(Utc::now()));
    paused.renewal_credentials = Set(false);
    paused.renewal_rejected_at = Set(Some(Utc::now()));
    paused.update(&f.db.db).await.unwrap();
    redemption_ledger::ActiveModel {
        game_account_id: Set(account),
        code: Set("COOKIECODE".to_owned()),
        source: Set("manual".to_owned()),
        state: Set("cookie_invalid".to_owned()),
        posts: Set(1),
        retcode: Set(Some(-1071)),
        next_attempt_at: Set(None),
        last_sent_at: Set(Some(Utc::now())),
        created_at: Set(Utc::now()),
        updated_at: Set(Utc::now()),
    }
    .insert(&f.db.db)
    .await
    .unwrap();
    f.hoyoverse.login(Ok(logged_in("42")));
    let Ok(Progress::Linked(linked)) = f.start().await else {
        panic!("linked expected");
    };
    assert!(!linked.newly_linked);
    // The stopped code is pending again, so one run is due.
    assert!(linked.redemption_due);
    let after = f.link().await.unwrap();
    assert_eq!(after.auth_status, "verified");
    assert_eq!(after.redemption_action, None);
    assert_eq!(after.redemption_action_at, None);
    assert_eq!(after.renewal_rejected_at, None);
    assert!(after.renewal_credentials);
    assert!(after.credential_version > link.credential_version);
    let code = redemption_ledger::Entity::find_by_id((account, "COOKIECODE".to_owned()))
        .one(&f.db.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(code.state, "pending");
}

#[tokio::test]
async fn refusals_drop_or_keep_the_attempt_as_the_owner_can_go_on() {
    let f = fixture().await;
    // A wrong password ends the attempt.
    f.hoyoverse.login(Err(upstream(-3208)));
    let failure = failed(f.start().await);
    assert!(matches!(failure.error, LoginError::WrongCredentials));
    assert!(failure.attempt.is_none());
    assert_eq!(f.holding(), 0);
    // An unknown answer at the start too; the number is only counted.
    f.hoyoverse.login(Err(upstream(-9999)));
    assert!(matches!(failed(f.start().await).error, LoginError::Unknown));
    assert!(f.logins.stats.retcodes().contains(&("login", -9999, 1)));
    // A refused CAPTCHA result keeps the attempt; a new CAPTCHA has to be loaded first.
    f.hoyoverse
        .login(Ok(LoginAnswer::Captcha(v3_captcha("s1"))))
        .login(Err(upstream(-3102)))
        .login(Ok(LoginAnswer::Captcha(v4_captcha("s2"))));
    waiting(f.start().await);
    let failure = failed(f.logins.solve_captcha(&f.actor, v3_result("s1")).await);
    assert!(matches!(failure.error, LoginError::CaptchaFailed));
    let kept = failure.attempt.unwrap();
    assert_eq!(
        (kept.state, kept.captcha.is_none()),
        ("captcha_required", true)
    );
    // A result without a CAPTCHA on screen, or for another one, is refused locally.
    assert!(matches!(
        failed(f.logins.solve_captcha(&f.actor, v3_result("s1")).await).error,
        LoginError::WrongStep
    ));
    let view = waiting(f.logins.refresh_captcha(&f.actor).await);
    let captcha = view.captcha.unwrap();
    assert_eq!(captcha.version, 4);
    assert_eq!(captcha.api_server, "gcaptcha4.captchami.com");
    assert_eq!(captcha.user_info.as_deref(), Some(r#"{"session_id":"s2"}"#));
    assert!(matches!(
        failed(f.logins.solve_captcha(&f.actor, v3_result("s2")).await).error,
        LoginError::Invalid(_)
    ));
    // A code while the CAPTCHA is due: the wrong step, the attempt stays.
    let failure = failed(f.logins.submit_code(&f.actor, "123456").await);
    assert!(matches!(failure.error, LoginError::WrongStep));
    assert_eq!(failure.attempt.unwrap().state, "captcha_required");
    assert_eq!(f.holding(), 1);
    // Cancel drops it at once; later steps find nothing.
    f.logins.cancel(&f.actor).await.unwrap();
    assert_eq!(f.holding(), 0);
    assert!(matches!(
        failed(f.logins.refresh_captcha(&f.actor).await).error,
        LoginError::NoAttempt
    ));
    assert!(f.link().await.is_none());
}

#[tokio::test]
async fn email_codes_are_budgeted_and_a_captcha_can_guard_a_new_code() {
    let f = fixture().await;
    f.hoyoverse.login(Ok(LoginAnswer::Email(ticket())));
    waiting(f.start().await);
    // The first code came with the answer: a new one only after the wait.
    let failure = failed(f.logins.resend_code(&f.actor).await);
    let LoginError::RateLimited { retry_at: Some(at) } = failure.error else {
        panic!("wait expected");
    };
    assert!(at > Utc::now());
    assert_eq!(failure.attempt.unwrap().state, "email_code_required");
    assert!(
        f.hoyoverse
            .sent()
            .iter()
            .all(|sent| !matches!(sent, Sent::SendEmail { .. }))
    );
    // Past the wait, HoYoverse asks for a CAPTCHA before sending; then sends.
    expire_resend_wait(&f);
    f.hoyoverse
        .email(Ok(EmailAnswer::Captcha(v3_captcha("e1"))))
        .email(Ok(EmailAnswer::Sent));
    let view = waiting(f.logins.resend_code(&f.actor).await);
    assert_eq!(
        (view.state, view.captcha_for),
        ("captcha_required", Some("email_code"))
    );
    let view = waiting(f.logins.solve_captcha(&f.actor, v3_result("e1")).await);
    assert_eq!(view.state, "email_code_required");
    // HoYoverse limiting the code requests keeps the code step.
    expire_resend_wait(&f);
    f.hoyoverse.email(Err(upstream(-3206)));
    let failure = failed(f.logins.resend_code(&f.actor).await);
    assert!(matches!(
        failure.error,
        LoginError::RateLimited { retry_at: None }
    ));
    assert_eq!(failure.attempt.unwrap().state, "email_code_required");
    // Wrong codes use up the budget, then the attempt ends.
    for _ in 0..MAX_CODES {
        f.hoyoverse.verify(Err(upstream(-3205)));
    }
    for left in (1..MAX_CODES).rev() {
        let failure = failed(f.logins.submit_code(&f.actor, "000000").await);
        assert!(matches!(failure.error, LoginError::CodeWrong));
        assert_eq!(failure.attempt.unwrap().code_attempts_left, Some(left));
    }
    let failure = failed(f.logins.submit_code(&f.actor, "000000").await);
    assert!(matches!(failure.error, LoginError::RateLimited { .. }));
    assert!(failure.attempt.is_none());
    assert_eq!(f.holding(), 0);
    // Malformed codes never reach HoYoverse.
    assert!(matches!(
        failed(f.logins.submit_code(&f.actor, "12 34").await).error,
        LoginError::Invalid(_)
    ));
}

fn expire_resend_wait(f: &Fixture) {
    let (hold, mut attempt) = f.logins.attempts.take(f.actor.user.id).unwrap();
    attempt.resend_at = None;
    f.logins.attempts.put(hold, attempt);
}

#[tokio::test]
async fn starts_are_limited_per_user_and_account_and_attempts_are_single() {
    let f = fixture().await;
    for _ in 0..limits::STARTS {
        f.hoyoverse.login(Ok(LoginAnswer::Captcha(v3_captcha("s"))));
        waiting(f.start().await);
    }
    // One attempt at a time: each start replaced the previous one.
    assert_eq!(f.holding(), 1);
    let failure = failed(f.start().await);
    let LoginError::RateLimited { retry_at: Some(at) } = failure.error else {
        panic!("rate limit expected");
    };
    assert!(at > Utc::now() + chrono::Duration::minutes(9));
    assert_eq!(f.count("rate_limited"), 1);
    // The refused start left the waiting attempt as it was.
    assert_eq!(f.holding(), 1);
    assert_eq!(
        f.logins.view(&f.actor).await.unwrap().state,
        "captcha_required"
    );
    // The refused start did not reach HoYoverse.
    assert_eq!(f.hoyoverse.sent().len(), limits::STARTS as usize);
    // A step while another request holds the attempt is refused, not sent twice.
    let other = ready_user(&f.db.db, "other").await;
    f.hoyoverse.login(Ok(LoginAnswer::Captcha(v3_captcha("o"))));
    waiting(
        f.logins
            .start(&other, "someone-else@example.test", password())
            .await,
    );
    let held = f.logins.attempts.take(other.user.id).unwrap();
    assert!(matches!(
        failed(f.logins.solve_captcha(&other, v3_result("o")).await).error,
        LoginError::Busy
    ));
    assert_eq!(f.logins.view(&other).await.unwrap().state, "busy");
    // A cancel during the request discards its result.
    f.logins.cancel(&other).await.unwrap();
    f.logins.attempts.put(held.0, held.1);
    assert_eq!(f.logins.view(&other).await.unwrap().state, "none");
    // Bad input never reaches HoYoverse.
    for (account, secret) in [("", "p"), ("a", ""), ("a\u{7}b", "p")] {
        assert!(matches!(
            failed(
                f.logins
                    .start(&other, account, Zeroizing::new(secret.to_owned()))
                    .await
            )
            .error,
            LoginError::Invalid(_)
        ));
    }
}

#[tokio::test]
async fn attempts_expire_and_take_the_encrypted_login_with_them() {
    let f = fixture_with_ttl(Duration::from_millis(200)).await;
    f.hoyoverse
        .login(Ok(LoginAnswer::Captcha(v3_captcha("s1"))));
    waiting(f.start().await);
    assert_eq!(f.holding(), 1);
    tokio::time::sleep(Duration::from_millis(400)).await;
    // The timer removed it although nobody asked.
    assert_eq!(f.holding(), 0);
    assert_eq!(f.logins.view(&f.actor).await.unwrap().state, "none");
    assert!(matches!(
        failed(f.logins.solve_captcha(&f.actor, v3_result("s1")).await).error,
        LoginError::NoAttempt
    ));
}

#[tokio::test]
async fn only_a_signed_in_session_can_log_in() {
    let f = fixture().await;
    let token = Identity {
        token_hash: "synthetic-api-token-hash".into(),
        user: f.actor.user.clone(),
        credential: Credential::ApiToken {
            id: uuid::Uuid::new_v4(),
            scope: crate::dashboard::auth::api_tokens::Scope::Run,
        },
    };
    assert!(matches!(
        failed(
            f.logins
                .start(&token, "someone@example.test", password())
                .await
        )
        .error,
        LoginError::App(Error::Unauthorized)
    ));
    assert!(matches!(
        f.logins.view(&token).await,
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        f.logins.cancel(&token).await,
        Err(Error::Unauthorized)
    ));
    assert!(f.hoyoverse.sent().is_empty());
    // Refused sessions are not counted as login outcomes.
    assert!(
        f.logins
            .stats
            .outcomes()
            .iter()
            .all(|(_, count)| *count == 0)
    );
}

#[tokio::test]
async fn device_ids_are_stable_per_user_and_shaped_like_genshin_py_s() {
    let f = fixture().await;
    let other = ready_user(&f.db.db, "other").await;
    let id = f.logins.device_id(f.actor.user.id).unwrap();
    assert_eq!(id, f.logins.device_id(f.actor.user.id).unwrap());
    assert_ne!(id, f.logins.device_id(other.user.id).unwrap());
    assert_eq!(id.len(), 16);
    assert!(
        id.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    );
    // Every outcome label exists from the start.
    let labels: Vec<_> = f
        .logins
        .stats
        .outcomes()
        .into_iter()
        .map(|(l, _)| l)
        .collect();
    assert_eq!(
        labels,
        [
            "linked",
            "captcha_required",
            "email_required",
            "wrong_credentials",
            "mismatch",
            "rate_limited",
            "failed"
        ]
    );
}

#[test]
fn accounts_are_masked() {
    assert_eq!(mask("someone@example.test"), "s***@example.test");
    assert_eq!(mask("player"), "p***");
    assert_eq!(mask("@x"), "***@x");
}

#[tokio::test]
async fn a_cancel_while_hoyoverse_logs_in_stores_nothing() {
    let f = fixture().await;
    f.hoyoverse
        .login(Ok(LoginAnswer::Captcha(v3_captcha("s1"))));
    waiting(f.start().await);
    // The CAPTCHA request is in flight (it holds the attempt) when the owner cancels.
    let (hold, attempt) = f.logins.attempts.take(f.actor.user.id).unwrap();
    f.logins.cancel(&f.actor).await.unwrap();
    drop(attempt);
    let LoginAnswer::LoggedIn(tokens) = logged_in("42") else {
        unreachable!()
    };
    assert!(matches!(
        f.logins.bind(&f.actor, hold, tokens).await,
        Err(LoginError::NoAttempt)
    ));
    assert!(f.link().await.is_none());
    assert!(
        !f.hoyoverse
            .sent()
            .iter()
            .any(|sent| matches!(sent, Sent::Mint { .. }))
    );
}

#[tokio::test]
async fn new_captchas_for_an_email_code_spend_the_code_budget() {
    let f = fixture().await;
    f.hoyoverse.login(Ok(LoginAnswer::Email(ticket())));
    waiting(f.start().await);
    expire_resend_wait(&f);
    for session in ["e1", "e2", "e3"] {
        f.hoyoverse
            .email(Ok(EmailAnswer::Captcha(v3_captcha(session))));
    }
    // The resend, then two new CAPTCHAs: three code requests.
    assert_eq!(
        waiting(f.logins.resend_code(&f.actor).await).captcha_for,
        Some("email_code")
    );
    for _ in 0..2 {
        waiting(f.logins.refresh_captcha(&f.actor).await);
    }
    let failure = failed(f.logins.refresh_captcha(&f.actor).await);
    assert!(matches!(
        failure.error,
        LoginError::RateLimited { retry_at: None }
    ));
    assert_eq!(failure.attempt.unwrap().state, "captcha_required");
    let requests = f
        .hoyoverse
        .sent()
        .iter()
        .filter(|sent| matches!(sent, Sent::SendEmail { .. }))
        .count();
    assert_eq!(requests, MAX_RESENDS as usize);
    // Solving the CAPTCHA continues the guarded request without spending more.
    f.hoyoverse.email(Ok(EmailAnswer::Sent));
    let view = waiting(f.logins.solve_captcha(&f.actor, v3_result("e3")).await);
    assert_eq!(view.state, "email_code_required");
}
