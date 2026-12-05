//! The attempt registry: one attempt per owner, busy while held, dropped when it ends.
use super::*;
use attoshoyodashboard::hoyolab::EncryptedLogin;

fn attempt(ttl: Duration) -> Attempt {
    let login = EncryptedLogin::encrypt("someone@example.test", "synthetic-password").unwrap();
    Attempt::new(login, "s***@example.test".into(), ttl)
}

#[tokio::test]
async fn one_attempt_per_owner_and_held_attempts_refuse_a_second_request() {
    let attempts = Arc::new(Attempts::default());
    let owner = Uuid::new_v4();
    assert_eq!(attempts.take(owner).err(), Some(Unavailable::Missing));
    let hold = attempts.begin(owner).unwrap();
    // Held by the start: neither another start nor a step may run.
    assert_eq!(attempts.begin(owner).err(), Some(Unavailable::Busy));
    assert_eq!(attempts.take(owner).err(), Some(Unavailable::Busy));
    assert_eq!(attempts.inspect(owner, |_| ()), Err(true));
    assert!(attempts.put(hold, attempt(ATTEMPT_TTL)));
    assert_eq!(attempts.holding(), 1);
    assert_eq!(
        attempts.inspect(owner, |a| a.email_hint.clone()),
        Ok("s***@example.test".into())
    );
    // A new start replaces (and drops) the waiting attempt.
    let hold = attempts.begin(owner).unwrap();
    assert_eq!(attempts.holding(), 0);
    attempts.put(hold, attempt(ATTEMPT_TTL));
    let (hold, taken) = attempts.take(owner).unwrap();
    assert_eq!(attempts.holding(), 0);
    // Putting it back works; a stale holder cannot end the newer attempt.
    attempts.put(hold, taken);
    let (current, taken) = attempts.take(owner).unwrap();
    attempts.finish(hold);
    assert_eq!(attempts.inspect(owner, |_| ()), Err(true));
    attempts.put(current, taken);
    assert_eq!(attempts.holding(), 1);
    // Finishing ends it; cancelling during a request discards the request's result.
    let (hold, taken) = attempts.take(owner).unwrap();
    drop(taken);
    attempts.finish(hold);
    assert_eq!(attempts.inspect(owner, |_| ()), Err(false));
    let hold = attempts.begin(owner).unwrap();
    assert!(attempts.cancel(owner));
    assert!(!attempts.put(hold, attempt(ATTEMPT_TTL)));
    assert_eq!(attempts.holding(), 0);
    assert!(!attempts.cancel(owner));
}

#[tokio::test]
async fn deadlines_drop_attempts_and_the_registry_is_bounded() {
    let attempts = Arc::new(Attempts::default());
    let owner = Uuid::new_v4();
    let hold = attempts.begin(owner).unwrap();
    attempts.put(hold, attempt(Duration::from_millis(100)));
    assert_eq!(attempts.holding(), 1);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(attempts.holding(), 0);
    // An attempt whose deadline passed while it was held is not put back.
    let hold = attempts.begin(owner).unwrap();
    let mut late = attempt(ATTEMPT_TTL);
    late.deadline = Instant::now();
    assert!(!attempts.put(hold, late));
    assert_eq!(attempts.inspect(owner, |_| ()), Err(false));
    // At most MAX_ATTEMPTS owners at once.
    for _ in 0..MAX_ATTEMPTS {
        let hold = attempts.begin(Uuid::new_v4()).unwrap();
        attempts.put(hold, attempt(ATTEMPT_TTL));
    }
    assert_eq!(
        attempts.begin(Uuid::new_v4()).err(),
        Some(Unavailable::Full)
    );
}

#[tokio::test]
async fn an_expired_busy_mark_survives_other_requests_until_the_owner_starts_anew() {
    let attempts = Arc::new(Attempts::default());
    let owner = Uuid::new_v4();
    let slow = attempts.begin(owner).unwrap();
    // The request has held the attempt longer than BUSY_FOR.
    if let Some(Slot::Busy { until, .. }) = attempts.lock().1.get_mut(&owner) {
        *until = Instant::now();
    }
    // Other owners' requests do not prune it: the slow request still holds its attempt.
    let other = attempts.begin(Uuid::new_v4()).unwrap();
    attempts.put(other, attempt(ATTEMPT_TTL));
    assert!(attempts.holds(slow));
    assert!(!attempts.is_busy(owner));
    assert_eq!(attempts.inspect(owner, |_| ()), Err(false));
    assert_eq!(attempts.take(owner).err(), Some(Unavailable::Missing));
    assert!(attempts.holds(slow));
    // The owner's new start replaces it; the slow request's result is then discarded.
    let fresh = attempts.begin(owner).unwrap();
    assert!(!attempts.holds(slow));
    assert!(attempts.holds(fresh));
    attempts.finish(slow);
    assert!(attempts.holds(fresh));
}
