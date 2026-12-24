#[path = "accounts_tests/password_rotation.rs"]
mod password_rotation;

use super::{Accounts, require_admin, require_ready, validate_username};
use crate::dashboard::{
    auth::{
        password::token_hash,
        sessions::{Credential, Identity, IssuedSession, Sessions},
    },
    db::entities::{app_device, audit, passkey, user},
    error::Error,
    test_support::{PASSWORD, TEMP_PASSWORD, TestDatabase},
};
use chrono::{Duration, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter,
    Set,
};
use uuid::Uuid;

fn policy_user() -> user::Model {
    user::Model {
        id: Uuid::new_v4(),
        username: "policy-user".to_owned(),
        password_hash: String::new(),
        is_admin: false,
        active: true,
        must_change_password: false,
        created_at: Utc::now(),
        last_login_at: None,
    }
}

async fn audit_count(
    db: &DatabaseConnection,
    actor: Option<Uuid>,
    target: Uuid,
    action: &str,
) -> u64 {
    let rows = audit::Entity::find()
        .filter(audit::Column::TargetUserId.eq(target))
        .filter(audit::Column::Action.eq(action))
        .all(db)
        .await
        .unwrap();
    assert!(rows.iter().all(|row| row.actor_user_id == actor));
    rows.len() as u64
}

async fn stub_passkey(db: &DatabaseConnection, owner: Uuid) -> Uuid {
    // Recovery only deletes rows: WebAuthn cryptography is tested by its own responsibility.
    let id = Uuid::new_v4();
    passkey::ActiveModel {
        id: Set(id),
        user_id: Set(owner),
        credential_id: Set(id.as_bytes().to_vec()),
        credential: Set(serde_json::json!({"test_stub": true})),
        label: Set("test credential".to_owned()),
        created_at: Set(Utc::now()),
        last_used_at: Set(None),
    }
    .insert(db)
    .await
    .map_err(Error::from)
    .unwrap();
    id
}

async fn identity(db: &DatabaseConnection, issued: &IssuedSession) -> Identity {
    Sessions::authenticate(db, &token_hash(&issued.token).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn startup_bootstrap_only_reads_credentials_for_an_empty_database() {
    let fixture = TestDatabase::new().await;
    let accounts = Accounts::new(fixture.db.clone(), Duration::days(7))
        .await
        .unwrap();
    assert!(matches!(
        accounts
            .bootstrap_if_empty(|| Err(Error::Invalid("missing synthetic initial credentials")))
            .await,
        Err(Error::Invalid(_))
    ));
    assert_eq!(user::Entity::find().count(&fixture.db).await.unwrap(), 0);
    accounts
        .bootstrap_if_empty(|| Ok(("synthetic-startup".into(), TEMP_PASSWORD.into())))
        .await
        .unwrap();
    accounts
        .bootstrap_if_empty(|| panic!("existing user must not read initial credentials"))
        .await
        .unwrap();
    assert_eq!(user::Entity::find().count(&fixture.db).await.unwrap(), 1);
    let (signed_in, _) = accounts
        .login("synthetic-startup".into(), TEMP_PASSWORD.into())
        .await
        .unwrap();
    // A successful sign-in is timestamped and audited.
    assert!(signed_in.last_login_at.is_some());
    assert_eq!(
        audit_count(&fixture.db, Some(signed_in.id), signed_in.id, "signed_in").await,
        1
    );
    assert!(matches!(
        accounts
            .bootstrap_admin("another".into(), TEMP_PASSWORD.into())
            .await,
        Err(Error::Invalid(_))
    ));
}

#[test]
fn username_validation_has_exact_ascii_bounds() {
    for name in ["a", "Admin09._-", &"a".repeat(64)] {
        assert!(validate_username(name).is_ok());
    }
    for name in ["", " a", "a b", "a/b", "a@b", "a\n", "é", &"a".repeat(65)] {
        assert!(matches!(validate_username(name), Err(Error::Invalid(_))));
    }
}

#[test]
fn readiness_and_admin_policy_are_shared() {
    let mut user = policy_user();
    assert!(require_ready(&user).is_ok());
    assert!(matches!(require_admin(&user), Err(Error::Forbidden)));
    user.is_admin = true;
    assert!(require_admin(&user).is_ok());
    user.must_change_password = true;
    assert!(matches!(
        require_ready(&user),
        Err(Error::PasswordChangeRequired)
    ));
    assert!(matches!(
        require_admin(&user),
        Err(Error::PasswordChangeRequired)
    ));
    user.active = false;
    assert!(matches!(require_ready(&user), Err(Error::Unauthorized)));
    assert!(matches!(require_admin(&user), Err(Error::Unauthorized)));
}

#[tokio::test]
async fn bootstrap_requires_empty_table_and_temporary_admin_must_change_password() {
    let test = TestDatabase::new().await;
    let accounts = Accounts::new(test.db.clone(), Duration::hours(1))
        .await
        .unwrap();
    let admin = accounts
        .bootstrap_admin("admin".to_owned(), TEMP_PASSWORD.to_owned())
        .await
        .unwrap();
    assert!(admin.is_admin && admin.active && admin.must_change_password);
    assert_eq!(
        audit_count(&test.db, None, admin.id, "bootstrap_admin").await,
        1
    );
    assert!(matches!(
        accounts
            .bootstrap_admin("second".to_owned(), TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::Invalid(_))
    ));
    assert_eq!(user::Entity::find().count(&test.db).await.unwrap(), 1);
    assert!(matches!(
        accounts
            .login("unknown".to_owned(), TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        accounts
            .login("admin".to_owned(), "wrong-password".to_owned())
            .await,
        Err(Error::Unauthorized)
    ));
    let (_, issued) = accounts
        .login("admin".to_owned(), TEMP_PASSWORD.to_owned())
        .await
        .unwrap();
    let actor = identity(&test.db, &issued).await;
    assert!(matches!(
        accounts.user_overview(&actor).await,
        Err(Error::PasswordChangeRequired)
    ));
    assert!(matches!(
        accounts
            .create_user(&actor, "blocked".to_owned(), TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::PasswordChangeRequired)
    ));
    // Temporary identities remain able to log out and change the password.
    let (_, second) = accounts
        .login("admin".to_owned(), TEMP_PASSWORD.to_owned())
        .await
        .unwrap();
    accounts.logout(&actor).await.unwrap();
    assert!(matches!(
        Sessions::authenticate(&test.db, &actor.token_hash).await,
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        accounts.logout(&actor).await,
        Err(Error::Unauthorized)
    ));
    // Logout revokes this token, not every session owned by the same user.
    let actor = identity(&test.db, &second).await;
    let (ready, replacement) = accounts
        .change_password(&actor, Some(TEMP_PASSWORD.to_owned()), PASSWORD.to_owned())
        .await
        .unwrap();
    assert!(!ready.must_change_password);
    let ready_actor = identity(&test.db, &replacement).await;
    assert_eq!(accounts.user_overview(&ready_actor).await.unwrap().len(), 1);
    assert_eq!(
        audit_count(&test.db, Some(admin.id), admin.id, "password_changed").await,
        1
    );
}

#[tokio::test]
async fn creation_and_recovery_audit_temporary_password_and_delete_only_target_passkeys() {
    let test = TestDatabase::new().await;
    let (accounts, admin) = test.ready_admin().await;
    let target = accounts
        .create_user(&admin, "member".to_owned(), TEMP_PASSWORD.to_owned())
        .await
        .unwrap();
    assert!(target.active && target.must_change_password && !target.is_admin);
    assert_eq!(
        audit_count(&test.db, Some(admin.user.id), target.id, "user_created").await,
        1
    );
    assert!(matches!(
        accounts
            .create_user(&admin, "member".to_owned(), TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::Conflict)
    ));
    assert_eq!(
        audit_count(&test.db, Some(admin.user.id), target.id, "user_created").await,
        1
    );
    let (_, first) = accounts
        .login("member".to_owned(), TEMP_PASSWORD.to_owned())
        .await
        .unwrap();
    let actor = identity(&test.db, &first).await;
    assert!(matches!(
        require_ready(&actor.user),
        Err(Error::PasswordChangeRequired)
    ));
    let (_, changed) = accounts
        .change_password(&actor, Some(TEMP_PASSWORD.to_owned()), PASSWORD.to_owned())
        .await
        .unwrap();
    let (_, other) = accounts
        .login("member".to_owned(), PASSWORD.to_owned())
        .await
        .unwrap();
    let target_key = stub_passkey(&test.db, target.id).await;
    let second_target_key = stub_passkey(&test.db, target.id).await;
    let admin_key = stub_passkey(&test.db, admin.user.id).await;
    let recovery = "recovery-temporary-password";
    accounts
        .reset_password(&admin, target.id, recovery.to_owned())
        .await
        .unwrap();
    for token in [&changed.token, &other.token] {
        assert!(matches!(
            Sessions::authenticate(&test.db, &token_hash(token).unwrap()).await,
            Err(Error::Unauthorized)
        ));
    }
    for key in [target_key, second_target_key] {
        assert!(
            passkey::Entity::find_by_id(key)
                .one(&test.db)
                .await
                .unwrap()
                .is_none()
        );
    }
    assert!(
        passkey::Entity::find_by_id(admin_key)
            .one(&test.db)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        Sessions::authenticate(&test.db, &admin.token_hash)
            .await
            .is_ok()
    );
    assert!(matches!(
        accounts
            .login("member".to_owned(), PASSWORD.to_owned())
            .await,
        Err(Error::Unauthorized)
    ));
    let (recovered, _) = accounts
        .login("member".to_owned(), recovery.to_owned())
        .await
        .unwrap();
    assert!(recovered.must_change_password && recovered.active);
    assert!(matches!(
        require_ready(&recovered),
        Err(Error::PasswordChangeRequired)
    ));
    assert_eq!(
        audit_count(&test.db, Some(admin.user.id), target.id, "password_reset").await,
        1
    );
}

#[tokio::test]
async fn disable_enable_keeps_password_and_passkeys_but_never_revives_old_sessions() {
    let test = TestDatabase::new().await;
    let (accounts, admin) = test.ready_admin().await;
    let target = accounts
        .create_user(&admin, "member".to_owned(), TEMP_PASSWORD.to_owned())
        .await
        .unwrap();
    let (_, issued) = accounts
        .login("member".to_owned(), TEMP_PASSWORD.to_owned())
        .await
        .unwrap();
    let key = stub_passkey(&test.db, target.id).await;
    let device = app_device::ActiveModel {
        id: Set(Uuid::new_v4()),
        user_id: Set(target.id),
        created_at: Set(Utc::now()),
        last_seen_at: Set(Utc::now()),
        push_subscription: Set(Some(vec![7; 40])),
        ..Default::default()
    }
    .insert(&test.db)
    .await
    .unwrap();
    accounts.set_active(&admin, target.id, false).await.unwrap();
    // Disabling stops push wake-ups; the installation itself stays registered.
    let kept = app_device::Entity::find_by_id(device.id)
        .one(&test.db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(kept.push_subscription, None);
    let disabled = user::Entity::find_by_id(target.id)
        .one(&test.db)
        .await
        .unwrap()
        .unwrap();
    assert!(!disabled.active);
    assert!(disabled.password_hash == target.password_hash);
    assert_eq!(disabled.must_change_password, target.must_change_password);
    assert!(
        passkey::Entity::find_by_id(key)
            .one(&test.db)
            .await
            .unwrap()
            .is_some()
    );
    assert!(matches!(
        accounts
            .login("member".to_owned(), TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::Unauthorized)
    ));
    accounts.set_active(&admin, target.id, true).await.unwrap();
    assert!(matches!(
        Sessions::authenticate(&test.db, &token_hash(&issued.token).unwrap()).await,
        Err(Error::Unauthorized)
    ));
    assert!(
        accounts
            .login("member".to_owned(), TEMP_PASSWORD.to_owned())
            .await
            .is_ok()
    );
    assert!(
        passkey::Entity::find_by_id(key)
            .one(&test.db)
            .await
            .unwrap()
            .is_some()
    );
    assert!(matches!(
        accounts.set_active(&admin, admin.user.id, false).await,
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        accounts.set_active(&admin, Uuid::new_v4(), false).await,
        Err(Error::NotFound)
    ));
    assert_eq!(
        audit_count(&test.db, Some(admin.user.id), target.id, "user_disabled").await,
        1
    );
    assert_eq!(
        audit_count(&test.db, Some(admin.user.id), target.id, "user_enabled").await,
        1
    );
}

#[tokio::test]
async fn admin_mutations_reauthenticate_instead_of_trusting_snapshot_or_other_owner() {
    let test = TestDatabase::new().await;
    let (accounts, admin) = test.ready_admin().await;
    let target = accounts
        .create_user(&admin, "member".to_owned(), TEMP_PASSWORD.to_owned())
        .await
        .unwrap();
    let (_, issued) = accounts
        .login("member".to_owned(), TEMP_PASSWORD.to_owned())
        .await
        .unwrap();
    let temporary = identity(&test.db, &issued).await;
    let (_, issued) = accounts
        .change_password(
            &temporary,
            Some(TEMP_PASSWORD.to_owned()),
            PASSWORD.to_owned(),
        )
        .await
        .unwrap();
    let member = identity(&test.db, &issued).await;
    assert!(matches!(
        accounts.user_overview(&member).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        accounts
            .reset_password(&member, admin.user.id, TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        accounts.set_active(&member, admin.user.id, false).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        accounts
            .create_user(&member, "no-admin".to_owned(), TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::Forbidden)
    ));
    // A ready admin snapshot paired with a different, nonadmin owner's token is not authority.
    let mixed = Identity {
        user: admin.user.clone(),
        token_hash: member.token_hash.clone(),
        credential: Credential::Session {
            expires_at: member.session_expires_at().unwrap(),
        },
    };
    assert!(matches!(
        accounts
            .create_user(&mixed, "mixed-owner".to_owned(), TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        accounts
            .reset_password(&mixed, target.id, TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        accounts.set_active(&mixed, target.id, false).await,
        Err(Error::Unauthorized)
    ));
    // A previously ready administrator snapshot cannot bypass current readiness.
    user::ActiveModel {
        id: Set(admin.user.id),
        must_change_password: Set(true),
        ..Default::default()
    }
    .update(&test.db)
    .await
    .map_err(Error::from)
    .unwrap();
    assert!(matches!(
        accounts
            .create_user(&admin, "not-ready".to_owned(), TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::PasswordChangeRequired)
    ));
    assert!(matches!(
        accounts
            .reset_password(&admin, target.id, TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::PasswordChangeRequired)
    ));
    assert!(matches!(
        accounts.set_active(&admin, target.id, false).await,
        Err(Error::PasswordChangeRequired)
    ));
    user::ActiveModel {
        id: Set(admin.user.id),
        must_change_password: Set(false),
        ..Default::default()
    }
    .update(&test.db)
    .await
    .map_err(Error::from)
    .unwrap();
    accounts.logout(&admin).await.unwrap();
    assert!(matches!(
        accounts.user_overview(&admin).await,
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        accounts
            .create_user(&admin, "stale-admin".to_owned(), TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        accounts
            .reset_password(&admin, target.id, TEMP_PASSWORD.to_owned())
            .await,
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        accounts.set_active(&admin, target.id, false).await,
        Err(Error::Unauthorized)
    ));
    assert_eq!(user::Entity::find().count(&test.db).await.unwrap(), 2);
    assert_eq!(
        audit_count(&test.db, Some(admin.user.id), target.id, "password_reset").await,
        0
    );
    assert!(
        user::Entity::find_by_id(target.id)
            .one(&test.db)
            .await
            .unwrap()
            .unwrap()
            .active
    );
}

#[tokio::test]
async fn reactivation_turns_automatic_rewards_off_but_keeps_their_times() {
    use crate::dashboard::db::entities::{hoyolab_account, reward_setting};
    let test = TestDatabase::new().await;
    let (accounts, admin) = test.ready_admin().await;
    let target = accounts
        .create_user(&admin, "member".to_owned(), TEMP_PASSWORD.to_owned())
        .await
        .unwrap();
    let now = Utc::now();
    let link = Uuid::new_v4();
    hoyolab_account::ActiveModel {
        id: Set(link),
        owner_user_id: Set(target.id),
        hoyolab_uid: Set(Some("100000001".to_owned())),
        encrypted_credentials: Set(Some(vec![7; 32])),
        credential_version: Set(1),
        auth_status: Set("verified".to_owned()),
        created_at: Set(now),
        updated_at: Set(now),
        verified_at: Set(None),
        ..Default::default()
    }
    .insert(&test.db)
    .await
    .unwrap();
    let setting = reward_setting::ActiveModel {
        id: Set(Uuid::new_v4()),
        hoyolab_account_id: Set(link),
        game_kind: Set("genshin".to_owned()),
        enabled: Set(true),
        local_time: Set("06:00".to_owned()),
        auth_status: Set("ready".to_owned()),
        next_run_at: Set(Some(now + Duration::hours(1))),
    }
    .insert(&test.db)
    .await
    .unwrap();
    accounts.set_active(&admin, target.id, false).await.unwrap();
    // Disabling alone leaves the schedule for the worker's own owner checks.
    let disabled = reward_setting::Entity::find_by_id(setting.id)
        .one(&test.db)
        .await
        .unwrap()
        .unwrap();
    assert!(disabled.enabled);
    // Re-enabling must not resume automatic reward POSTs without the owner opting in again.
    accounts.set_active(&admin, target.id, true).await.unwrap();
    let reenabled = reward_setting::Entity::find_by_id(setting.id)
        .one(&test.db)
        .await
        .unwrap()
        .unwrap();
    assert!(!reenabled.enabled);
    assert_eq!(reenabled.next_run_at, None);
    assert_eq!(reenabled.local_time, "06:00");
}
