//! The in-memory login attempts: at most one per user, each with a hard deadline.
//!
//! An attempt holds the RSA-encrypted login (`EncryptedLogin`, which HoYoverse accepts as
//! the login itself) only while a CAPTCHA or an email code is outstanding, because the
//! login has to be sent again after either. The plaintext password never reaches this
//! module. The attempt is dropped (and the encrypted form overwritten) when the login
//! succeeds, fails for good, is cancelled or replaced, or when its deadline passes (a timer
//! removes it even if the owner never comes back).
//!
//! While a request works on an attempt, the attempt is taken out of the map and the slot
//! is marked busy: a concurrent request of the same owner gets `Busy` instead of sending a
//! second login, and a cancel during the request means the request's result is discarded.
//! If the request's future is dropped (the client went away), the attempt goes with it; the
//! owner may start anew once the busy mark is older than `BUSY_FOR`. An expired busy mark is
//! never removed by other owners' requests (a slow request still finishes its login), only
//! replaced by the owner's own new start, or pruned long after (`BUSY_FOR` + `ATTEMPT_TTL`).
use attoshoyodashboard::hoyolab::{ActionTicket, Captcha, EncryptedLogin};
use chrono::{DateTime, Utc};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

#[cfg(test)]
#[path = "attempts_tests.rs"]
mod tests;

/// How long a started attempt may wait for the owner's CAPTCHA or code.
pub(super) const ATTEMPT_TTL: Duration = Duration::from_secs(10 * 60);
/// Longest a single request may hold an attempt (a few upstream requests of at most 20 s).
const BUSY_FOR: Duration = Duration::from_secs(3 * 60);
/// Attempts kept at once across all users; more starts wait until one ends.
const MAX_ATTEMPTS: usize = 256;

/// What HoYoverse waits for.
pub(super) enum Step {
    /// A CAPTCHA; `None` after a refused result until a new one is loaded.
    Captcha {
        captcha: Option<Captcha>,
        purpose: CaptchaFor,
    },
    /// The emailed code for this ticket.
    EmailCode { ticket: ActionTicket },
}

/// What the solved CAPTCHA is sent with.
pub(super) enum CaptchaFor {
    /// The login again.
    Login,
    /// A new email code for this ticket.
    EmailCode(ActionTicket),
}

pub(super) struct Attempt {
    pub(super) login: EncryptedLogin,
    /// The account with most of it masked, to say where the code went.
    pub(super) email_hint: String,
    pub(super) step: Step,
    pub(super) deadline: Instant,
    pub(super) expires_at: DateTime<Utc>,
    /// Login requests sent so far (the start included).
    pub(super) logins: u32,
    /// Codes checked so far.
    pub(super) codes: u32,
    /// New codes requested so far (HoYoverse sends the first one itself).
    pub(super) resends: u32,
    /// No new code before this.
    pub(super) resend_at: Option<(Instant, DateTime<Utc>)>,
    /// CAPTCHA results sent with code requests so far.
    pub(super) code_captchas: u32,
}

impl Attempt {
    pub(super) fn new(login: EncryptedLogin, email_hint: String, ttl: Duration) -> Self {
        Self {
            login,
            email_hint,
            step: Step::Captcha {
                captcha: None,
                purpose: CaptchaFor::Login,
            },
            deadline: Instant::now() + ttl,
            expires_at: Utc::now() + chrono::Duration::from_std(ttl).unwrap_or_default(),
            logins: 0,
            codes: 0,
            resends: 0,
            resend_at: None,
            code_captchas: 0,
        }
    }
}

enum Slot {
    Waiting {
        generation: u64,
        attempt: Box<Attempt>,
    },
    Busy {
        generation: u64,
        until: Instant,
    },
}

/// Why an attempt could not be taken.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unavailable {
    /// None (never started, cancelled, finished or expired).
    Missing,
    /// Another request of the owner holds it.
    Busy,
    /// Too many attempts across all users.
    Full,
}

/// A taken attempt's ticket: only its holder may put it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Hold {
    owner: Uuid,
    generation: u64,
}

#[derive(Default)]
pub(super) struct Attempts {
    slots: Mutex<(u64, HashMap<Uuid, Slot>)>,
}

impl Attempts {
    fn lock(&self) -> std::sync::MutexGuard<'_, (u64, HashMap<Uuid, Slot>)> {
        self.slots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Starts a new attempt for `owner`, replacing (and dropping) a waiting one.
    pub(super) fn begin(&self, owner: Uuid) -> Result<Hold, Unavailable> {
        let now = Instant::now();
        let mut guard = self.lock();
        let (next, slots) = &mut *guard;
        slots.retain(|_, slot| live(slot, now));
        match slots.get(&owner) {
            Some(Slot::Busy { until, .. }) if now < *until => return Err(Unavailable::Busy),
            None if slots.len() >= MAX_ATTEMPTS => return Err(Unavailable::Full),
            _ => {}
        }
        *next += 1;
        let generation = *next;
        slots.insert(
            owner,
            Slot::Busy {
                generation,
                until: now + BUSY_FOR,
            },
        );
        Ok(Hold { owner, generation })
    }

    /// Whether a request of the owner holds the attempt right now.
    pub(super) fn is_busy(&self, owner: Uuid) -> bool {
        let now = Instant::now();
        matches!(self.lock().1.get(&owner), Some(Slot::Busy { until, .. }) if now < *until)
    }

    /// Takes the owner's waiting attempt for one request.
    pub(super) fn take(&self, owner: Uuid) -> Result<(Hold, Attempt), Unavailable> {
        let now = Instant::now();
        let mut guard = self.lock();
        let (next, slots) = &mut *guard;
        slots.retain(|_, slot| live(slot, now));
        match slots.remove(&owner) {
            Some(Slot::Waiting { attempt, .. }) => {
                let attempt = *attempt;
                *next += 1;
                let generation = *next;
                slots.insert(
                    owner,
                    Slot::Busy {
                        generation,
                        until: now + BUSY_FOR,
                    },
                );
                Ok((Hold { owner, generation }, attempt))
            }
            Some(busy) => {
                let held = matches!(busy, Slot::Busy { until, .. } if now < until);
                slots.insert(owner, busy);
                // An expired busy mark has nothing to take; a new start replaces it.
                Err(if held {
                    Unavailable::Busy
                } else {
                    Unavailable::Missing
                })
            }
            None => Err(Unavailable::Missing),
        }
    }

    /// Puts a held attempt back to wait for the owner, unless it was cancelled (or replaced)
    /// meanwhile or its deadline passed; then it is dropped and `false` returned. Arms the
    /// expiry timer.
    pub(super) fn put(self: &Arc<Self>, hold: Hold, attempt: Attempt) -> bool {
        let deadline = attempt.deadline;
        {
            let mut guard = self.lock();
            let (_, slots) = &mut *guard;
            let held = matches!(
                slots.get(&hold.owner),
                Some(Slot::Busy { generation, .. }) if *generation == hold.generation
            );
            if !held || Instant::now() >= deadline {
                if held {
                    slots.remove(&hold.owner);
                }
                return false;
            }
            slots.insert(
                hold.owner,
                Slot::Waiting {
                    generation: hold.generation,
                    attempt: Box::new(attempt),
                },
            );
        }
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let attempts = Arc::downgrade(self);
            runtime.spawn(async move {
                tokio::time::sleep_until(deadline.into()).await;
                if let Some(attempts) = attempts.upgrade() {
                    attempts.expire(hold);
                }
            });
        }
        true
    }

    /// Ends a held attempt (it is already out of the map and dropped by the caller).
    pub(super) fn finish(&self, hold: Hold) {
        let mut guard = self.lock();
        let (_, slots) = &mut *guard;
        if matches!(
            slots.get(&hold.owner),
            Some(Slot::Busy { generation, .. }) if *generation == hold.generation
        ) {
            slots.remove(&hold.owner);
        }
    }

    /// Whether `hold` is still the owner's current attempt: not cancelled or replaced
    /// meanwhile (an expired busy mark that nobody replaced still counts, see `live`).
    pub(super) fn holds(&self, hold: Hold) -> bool {
        matches!(
            self.lock().1.get(&hold.owner),
            Some(Slot::Busy { generation, .. }) if *generation == hold.generation
        )
    }

    /// Drops whatever the owner has; a running request's result is then discarded.
    pub(super) fn cancel(&self, owner: Uuid) -> bool {
        self.lock().1.remove(&owner).is_some()
    }

    /// Calls `view` with the owner's waiting attempt, or says it is busy (`Err(true)`) or
    /// missing (`Err(false)`, an expired busy mark too: a new start may replace it).
    pub(super) fn inspect<T>(
        &self,
        owner: Uuid,
        view: impl FnOnce(&Attempt) -> T,
    ) -> Result<T, bool> {
        let now = Instant::now();
        let mut guard = self.lock();
        let (_, slots) = &mut *guard;
        slots.retain(|_, slot| live(slot, now));
        match slots.get(&owner) {
            Some(Slot::Waiting { attempt, .. }) => Ok(view(attempt)),
            Some(Slot::Busy { until, .. }) => Err(now < *until),
            None => Err(false),
        }
    }

    /// The timer: removes the attempt if it is still the one the timer was armed for.
    fn expire(&self, hold: Hold) {
        let mut guard = self.lock();
        let (_, slots) = &mut *guard;
        if matches!(
            slots.get(&hold.owner),
            Some(Slot::Waiting { generation, .. }) if *generation == hold.generation
        ) {
            slots.remove(&hold.owner);
        }
    }

    /// Attempts that hold an encrypted login right now (waiting ones).
    #[cfg(test)]
    pub(super) fn holding(&self) -> usize {
        self.lock()
            .1
            .values()
            .filter(|slot| matches!(slot, Slot::Waiting { .. }))
            .count()
    }
}

/// What pruning keeps: waiting attempts before their deadline, and busy marks until long
/// after they expired, so a slow request's `holds` stays true unless the owner starts anew.
fn live(slot: &Slot, now: Instant) -> bool {
    match slot {
        Slot::Waiting { attempt, .. } => now < attempt.deadline,
        Slot::Busy { until, .. } => now < *until + ATTEMPT_TTL,
    }
}
