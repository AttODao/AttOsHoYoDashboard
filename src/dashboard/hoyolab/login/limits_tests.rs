//! Start budgets per user and per account.
use super::*;

#[test]
fn starts_are_budgeted_per_user_and_per_account() {
    let limits = StartLimits::default();
    let (alice, bob) = (Uuid::new_v4(), Uuid::new_v4());
    let now = Instant::now();
    let one = account_key("one@example.test");
    for _ in 0..STARTS {
        assert!(limits.admit(alice, one, now).is_ok());
    }
    let refill = limits.admit(alice, one, now).unwrap_err();
    assert!(refill > Utc::now() + chrono::Duration::minutes(9));
    // The same user with another account, and the same account from another user, wait too.
    assert!(
        limits
            .admit(alice, account_key("two@example.test"), now)
            .is_err()
    );
    assert!(
        limits
            .admit(bob, account_key(" ONE@example.test "), now)
            .is_err()
    );
    // A refused start spends nothing: bob still has his whole budget for another account.
    for _ in 0..STARTS {
        assert!(
            limits
                .admit(bob, account_key("three@example.test"), now)
                .is_ok()
        );
    }
    // After the window everything refills.
    let later = now + WINDOW;
    assert!(limits.admit(alice, one, later).is_ok());
}

#[test]
fn account_keys_normalize_and_hide_the_address() {
    assert_eq!(
        account_key(" One@Example.test "),
        account_key("one@example.test")
    );
    assert_ne!(
        account_key("one@example.test"),
        account_key("two@example.test")
    );
    assert!(!format!("{:?}", account_key("one@example.test")).contains("example"));
}
