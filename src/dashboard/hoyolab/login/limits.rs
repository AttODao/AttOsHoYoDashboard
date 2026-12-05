//! Login starts per user and per HoYoverse account, kept in memory.
//!
//! Each start sends the password to HoYoverse, so starts are budgeted (`STARTS` per
//! `WINDOW`) both per AHD user and per account identifier, so a wrong password typed
//! repeatedly or one account tried from several AHD users stops early, before HoYoverse
//! locks the account. The account is keyed by a hash of its normalized form; the address
//! itself is not kept. Both budgets are checked before either is spent.
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};
use uuid::Uuid;

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;

pub(super) const STARTS: u32 = 5;
pub(super) const WINDOW: Duration = Duration::from_secs(10 * 60);
const MAX_BUCKETS: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    User(Uuid),
    Account([u8; 32]),
}

/// The account key: SHA-256 of the trimmed, lower-cased identifier.
pub(super) fn account_key(account: &str) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"ahd-hoyoverse-login-account\0");
    hash.update(account.trim().to_lowercase().as_bytes());
    hash.finalize().into()
}

#[derive(Default)]
pub(super) struct StartLimits(Mutex<HashMap<Key, (Instant, u32)>>);

impl StartLimits {
    /// Spends one start of both budgets, or says when the exhausted one refills.
    pub(super) fn admit(
        &self,
        user: Uuid,
        account: [u8; 32],
        now: Instant,
    ) -> Result<(), DateTime<Utc>> {
        let mut buckets = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if buckets.len() >= MAX_BUCKETS {
            buckets.retain(|_, (started, _)| now.duration_since(*started) < WINDOW);
        }
        let keys = [Key::User(user), Key::Account(account)];
        let mut refill = None;
        for key in keys {
            if let Some((started, count)) = buckets.get(&key)
                && now.duration_since(*started) < WINDOW
                && *count >= STARTS
            {
                let left = WINDOW.saturating_sub(now.duration_since(*started));
                refill = refill.max(Some(left));
            }
        }
        if let Some(left) = refill {
            return Err(Utc::now() + chrono::Duration::from_std(left).unwrap_or_default());
        }
        for key in keys {
            let bucket = buckets.entry(key).or_insert((now, 0));
            if now.duration_since(bucket.0) >= WINDOW {
                *bucket = (now, 0);
            }
            bucket.1 += 1;
        }
        Ok(())
    }
}
