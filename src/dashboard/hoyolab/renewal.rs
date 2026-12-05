//! Renewing a link's tokens from its stored `stoken` after HoYoLAB rejected them.
//!
//! Only a rejection triggers it (never a schedule), and each rejected request is renewed
//! at most once and resent at most once by its caller. The caller holds the owner's
//! operation lock (`Operations::acquire`), which every upstream workflow of an owner takes,
//! so renewals are single-flight per owner: a second rejection of the same stale tokens
//! finds fresher stored ones and reuses them without asking HoYoverse again (genshin.py's
//! stale-token comparison).
//!
//! Binding: the minted `ltoken_v2` must pass the same identity check as a Cookie
//! registration (both identity endpoints name the link's verified UID) before anything is
//! stored, so a renewal never changes which HoYoLAB account a link uses. That is why it
//! keeps `credential_version`: plans, reward runs and caches bound to the version stay
//! valid, and nothing they planned is sent twice (only the caller's single resend). Pauses
//! and ledgers are not touched; a Cookie update still ends them.
//!
//! Failures fall back to the caller's behaviour without renewal. When HoYoverse refuses the
//! `stoken` itself (or the minted tokens name another account), the `stoken` is dropped
//! from the sealed credentials and `renewal_rejected_at` is set, so it is not retried on
//! every request and notices can ask for a new HoYoverse login.
use super::{credentials::Credentials, gateway, gateway::Gateway, store::CookieStore};
use crate::dashboard::{
    auth::accounts::{lock_user, record, require_ready},
    db::entities::hoyolab_account,
    error::{Error, Result},
};
use attoshoyodashboard::hoyolab::{Result as UpstreamResult, stoken_rejected};
use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, IntoActiveModel, QueryFilter,
    Set, TransactionTrait,
};
use std::{collections::BTreeMap, future::Future, sync::Mutex};
use uuid::Uuid;

#[cfg(test)]
#[path = "renewal_tests.rs"]
mod tests;

/// What met the rejection (`/metrics` label `trigger`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::dashboard) enum Trigger {
    /// A code redemption request.
    Redemption,
    /// A read: game status, calendar, endgame modes, reward status, verification.
    Read,
    /// The daily check-in worker.
    Checkin,
}

impl Trigger {
    pub(in crate::dashboard) const ALL: [Self; 3] = [Self::Redemption, Self::Read, Self::Checkin];

    pub(in crate::dashboard) fn label(self) -> &'static str {
        match self {
            Self::Redemption => "redemption",
            Self::Read => "read",
            Self::Checkin => "checkin",
        }
    }
}

/// How a renewal that asked HoYoverse ended (`/metrics` label `outcome`). Links without an
/// `stoken` are not counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::dashboard) enum Outcome {
    Renewed,
    /// HoYoverse refused the `stoken` (or its tokens named another account): it was dropped.
    StokenRejected,
    /// Network, an unreadable or unclassified answer, or a failed store.
    Failed,
}

impl Outcome {
    pub(in crate::dashboard) const ALL: [Self; 3] =
        [Self::Renewed, Self::StokenRejected, Self::Failed];

    pub(in crate::dashboard) fn label(self) -> &'static str {
        match self {
            Self::Renewed => "renewed",
            Self::StokenRejected => "stoken_rejected",
            Self::Failed => "failed",
        }
    }
}

/// Renewals since start, by trigger and outcome.
#[derive(Default)]
pub(in crate::dashboard) struct RenewalStats {
    counts: Mutex<BTreeMap<(&'static str, &'static str), u64>>,
}

impl RenewalStats {
    fn count(&self, trigger: Trigger, outcome: Outcome) {
        *self
            .counts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry((trigger.label(), outcome.label()))
            .or_default() += 1;
    }

    /// `(trigger, outcome, count)` for every trigger and outcome.
    pub(in crate::dashboard) fn counts(&self) -> Vec<(&'static str, &'static str, u64)> {
        let counts = self
            .counts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Trigger::ALL
            .iter()
            .flat_map(|trigger| {
                Outcome::ALL.iter().map(|outcome| {
                    let key = (trigger.label(), outcome.label());
                    (key.0, key.1, counts.get(&key).copied().unwrap_or(0))
                })
            })
            .collect()
    }
}

/// What lets HoYoLAB accept a link again, for notices and screens (`remedy` fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::dashboard) enum Remedy {
    /// HoYoverse refused the stored `stoken`: a new HoYoverse login (or a Cookie).
    HoyoverseLogin,
    /// The Cookie stopped working and no `stoken` was refused: a fresh Cookie or a
    /// HoYoverse login.
    Cookie,
}

impl Remedy {
    /// None while the link works (or its Cookie was removed on purpose).
    pub(in crate::dashboard) fn of(link: &hoyolab_account::Model) -> Option<Self> {
        if link.auth_status == "removed" {
            None
        } else if link.renewal_rejected_at.is_some() {
            Some(Self::HoyoverseLogin)
        } else if link.auth_status == "cookie_invalid"
            || link.redemption_action.as_deref() == Some("cookie_invalid")
        {
            Some(Self::Cookie)
        } else {
            None
        }
    }

    pub(in crate::dashboard) fn label(self) -> &'static str {
        match self {
            Self::HoyoverseLogin => "hoyoverse_login",
            Self::Cookie => "cookie",
        }
    }
}

/// The link a rejected request was made for: its owner, id and credential version.
#[derive(Clone, Copy, Debug)]
pub(in crate::dashboard) struct RenewalTarget {
    pub(in crate::dashboard) owner: Uuid,
    pub(in crate::dashboard) link: Uuid,
    pub(in crate::dashboard) credential_version: i64,
}

impl RenewalTarget {
    pub(in crate::dashboard) fn of(link: &hoyolab_account::Model) -> Self {
        Self {
            owner: link.owner_user_id,
            link: link.id,
            credential_version: link.credential_version,
        }
    }
}

/// One renewal's steps, before counting.
enum Step {
    /// The stored tokens are already newer than the rejected ones.
    Fresh(Credentials),
    /// No `stoken`, or the link is no longer the one the request was made for.
    Skipped,
    Renewed(Credentials),
    Rejected,
    Failed,
}

impl<G: Gateway> CookieStore<G> {
    /// Renews the target link's tokens after HoYoLAB rejected `failed`, and returns the
    /// credentials to resend the request with once; None means "behave as without renewal".
    /// The caller holds the owner's operation lock (see the module documentation).
    pub(in crate::dashboard) async fn renew(
        &self,
        target: RenewalTarget,
        failed: &Credentials,
        trigger: Trigger,
    ) -> Option<Credentials> {
        let step = match self.renew_steps(target, failed).await {
            Ok(step) => step,
            Err(error) => {
                tracing::warn!(error = %error, trigger = trigger.label(), "HoYoLAB token renewal not stored");
                Step::Failed
            }
        };
        let (outcome, fresh) = match step {
            Step::Fresh(fresh) => return Some(fresh),
            Step::Skipped => return None,
            Step::Renewed(fresh) => (Outcome::Renewed, Some(fresh)),
            Step::Rejected => (Outcome::StokenRejected, None),
            Step::Failed => (Outcome::Failed, None),
        };
        self.renewals.count(trigger, outcome);
        tracing::info!(
            trigger = trigger.label(),
            outcome = outcome.label(),
            "HoYoLAB token renewal"
        );
        fresh
    }

    /// Runs a read with `cookie`; when HoYoLAB rejects the tokens, renews once and runs it
    /// once more with the fresh credentials, which then replace `*cookie`. Only for
    /// requests that are safe to send again (reads); the caller holds the operation lock.
    pub(in crate::dashboard) async fn renewing<T, F, Fut>(
        &self,
        target: RenewalTarget,
        cookie: &mut Credentials,
        trigger: Trigger,
        request: F,
    ) -> UpstreamResult<T>
    where
        F: Fn(Credentials) -> Fut,
        Fut: Future<Output = UpstreamResult<T>>,
    {
        match request(cookie.clone()).await {
            Err(error) if gateway::cookie_invalid(&error) => {
                match self.renew(target, cookie, trigger).await {
                    Some(fresh) => {
                        *cookie = fresh;
                        request(cookie.clone()).await
                    }
                    None => Err(error),
                }
            }
            other => other,
        }
    }

    async fn renew_steps(&self, target: RenewalTarget, failed: &Credentials) -> Result<Step> {
        let tx = self.db.begin().await?;
        let Some((_, stored)) = self.renewable_in(&tx, target).await? else {
            return Ok(Step::Skipped);
        };
        tx.commit().await?;
        if !stored.same_tokens(failed) {
            return Ok(Step::Fresh(stored));
        }
        if !stored.has_renewal() {
            return Ok(Step::Skipped);
        }
        let tokens = match self.gateway.renew(&stored).await {
            Ok(tokens) => tokens,
            Err(error) if stoken_rejected(&error) => {
                tracing::warn!(retcode = %gateway::error_code(&error), "stoken refused");
                return self.drop_stoken(target, &stored).await;
            }
            Err(error) => {
                tracing::warn!(retcode = %gateway::error_code(&error), "stoken renewal failed");
                return Ok(Step::Failed);
            }
        };
        let Ok(fresh) = stored.renewed(&tokens) else {
            return Ok(Step::Failed);
        };
        // The same identity check as a registration: both endpoints, the verified UID.
        match self.gateway.identity(&fresh).await {
            Ok((account, community)) if account == community && account == fresh.claimed_uid() => {}
            Ok(_) => {
                tracing::warn!("renewed tokens name another HoYoLAB account");
                return self.drop_stoken(target, &stored).await;
            }
            Err(error) => {
                tracing::warn!(retcode = %gateway::error_code(&error), "renewed tokens not confirmed");
                return Ok(Step::Failed);
            }
        }
        let tx = self.db.begin().await?;
        let Some((row, current)) = self.renewable_in(&tx, target).await? else {
            return Ok(Step::Failed);
        };
        if !current.same_tokens(&stored) || !current.has_renewal() {
            return Ok(Step::Failed);
        }
        let uid = row.hoyolab_uid.clone().ok_or(Error::Internal)?;
        let sealed = self.key.seal(target.owner, Some(&uid), &fresh)?;
        let mut row = row.into_active_model();
        row.encrypted_credentials = Set(Some(sealed));
        row.redemption_credentials = Set(true);
        row.renewal_credentials = Set(true);
        row.renewal_rejected_at = Set(None);
        row.renewed_at = Set(Some(Utc::now()));
        row.updated_at = Set(Utc::now());
        row.update(&tx).await?;
        record(&tx, None, target.owner, "hoyolab_credentials_renewed").await?;
        tx.commit().await?;
        Ok(Step::Renewed(fresh))
    }

    /// Forgets the refused `stoken` (keeping the rest) and records when, unless the link
    /// changed meanwhile.
    async fn drop_stoken(&self, target: RenewalTarget, stored: &Credentials) -> Result<Step> {
        let tx = self.db.begin().await?;
        let Some((row, current)) = self.renewable_in(&tx, target).await? else {
            return Ok(Step::Rejected);
        };
        if !current.same_tokens(stored) || !current.has_renewal() {
            return Ok(Step::Rejected);
        }
        let uid = row.hoyolab_uid.clone().ok_or(Error::Internal)?;
        let sealed = self
            .key
            .seal(target.owner, Some(&uid), &stored.without_renewal())?;
        let mut row = row.into_active_model();
        row.encrypted_credentials = Set(Some(sealed));
        row.renewal_credentials = Set(false);
        row.renewal_rejected_at = Set(Some(Utc::now()));
        row.updated_at = Set(Utc::now());
        row.update(&tx).await?;
        record(&tx, None, target.owner, "hoyolab_stoken_rejected").await?;
        tx.commit().await?;
        Ok(Step::Rejected)
    }

    /// Under the owner's row lock: the target link and its credentials, while it is still
    /// the same verified binding (same id and version, a UID, `verified` or
    /// `cookie_invalid`) of an active user who finished setup.
    async fn renewable_in(
        &self,
        tx: &DatabaseTransaction,
        target: RenewalTarget,
    ) -> Result<Option<(hoyolab_account::Model, Credentials)>> {
        if self.is_closing() {
            return Ok(None);
        }
        let user = match lock_user(tx, target.owner).await {
            Ok(user) => user,
            Err(Error::NotFound) => return Ok(None),
            Err(error) => return Err(error),
        };
        if require_ready(&user).is_err() {
            return Ok(None);
        }
        let Some(row) = hoyolab_account::Entity::find()
            .filter(hoyolab_account::Column::OwnerUserId.eq(target.owner))
            .one(tx)
            .await?
            .filter(|row| {
                row.id == target.link
                    && row.credential_version == target.credential_version
                    && row.hoyolab_uid.is_some()
                    && matches!(row.auth_status.as_str(), "verified" | "cookie_invalid")
            })
        else {
            return Ok(None);
        };
        let Some(blob) = row.encrypted_credentials.as_deref() else {
            return Ok(None);
        };
        let cookie = self
            .key
            .open(target.owner, row.hoyolab_uid.as_deref(), blob)?;
        Ok(Some((row, cookie)))
    }
}
