//! A finished HoYoverse login stored on the owner's link, through the same policy code as
//! a pasted Cookie.
//!
//! The login's account must be the link's verified HoYoLAB account (no other-account
//! replacement); a user without a link gets one. The `stoken` mints `ltoken_v2` and
//! `cookie_token_v2` (the renewal endpoint), and those go through
//! `CookieStore::accept_verified` as a newly submitted Cookie: both identity endpoints must
//! name the account, roles are synchronised, and a Cookie-invalid state, a redemption pause
//! and a refused-`stoken` record end exactly as after a Cookie re-registration. Nothing is
//! stored unless all of that passes.
//!
//! A cancel (or a new start) while this runs is honoured until the minted tokens go to the
//! identity check: the attempt is checked after the operation lock and after minting.
//! Once `accept_verified` runs, the store completes.
use super::{
    attempts::Hold,
    gateway::LoginGateway,
    outcome::{Linked, LoginError, Stage, classify},
    service::Logins,
};
use crate::dashboard::{
    auth::{accounts::record, sessions::Identity},
    db::entities::hoyolab_account,
    error::Error,
    hoyolab::{credentials::Credentials, gateway, gateway::Gateway},
};
use attoshoyodashboard::hoyolab::LoginTokens;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, TransactionTrait};

impl<L: LoginGateway, G: Gateway> Logins<L, G> {
    pub(super) async fn bind(
        &self,
        actor: &Identity,
        hold: Hold,
        tokens: LoginTokens,
    ) -> Result<Linked, LoginError> {
        let owner = actor.user.id;
        // One upstream operation per owner, as for a Cookie submission.
        let _operation = self.store.operations.acquire(owner).await;
        if !self.attempts.holds(hold) {
            return Err(LoginError::NoAttempt);
        }
        let tx = self.store.db.begin().await.map_err(Error::from)?;
        self.store.actor_locked(&tx, actor).await?;
        let expected = hoyolab_account::Entity::find()
            .filter(hoyolab_account::Column::OwnerUserId.eq(owner))
            .one(&tx)
            .await
            .map_err(Error::from)?
            .and_then(|row| row.hoyolab_uid);
        tx.commit().await.map_err(Error::from)?;
        if let Some(linked) = &expected
            && *linked != tokens.aid
        {
            return Err(LoginError::Mismatch {
                linked_uid: linked.clone(),
                login_uid: tokens.aid,
            });
        }
        let minted = match self.gateway.mint(&tokens).await {
            Ok(minted) => minted,
            Err(error) => {
                self.upstream(Stage::Mint, &error);
                return Err(match classify(&error, Stage::Mint) {
                    LoginError::Unreachable => LoginError::Unreachable,
                    _ => LoginError::Unknown,
                });
            }
        };
        let credentials = Credentials::from_login(&tokens, &minted).map_err(|_| {
            tracing::warn!("HoYoverse login returned unusable tokens");
            LoginError::Unknown
        })?;
        drop(tokens);
        if !self.attempts.holds(hold) {
            return Err(LoginError::NoAttempt);
        }
        match self
            .store
            .accept_verified(actor, &credentials, expected.as_deref(), true)
            .await
        {
            Ok(()) => {}
            Err(Error::Upstream(error)) => {
                self.upstream(Stage::Verify, &error);
                return Err(if gateway::transient(&error) {
                    LoginError::Unreachable
                } else {
                    LoginError::Unknown
                });
            }
            Err(Error::Forbidden) => {
                // The minted tokens named another account, or another AHD user already
                // links this one.
                tracing::warn!("HoYoverse login tokens failed the identity check");
                return Err(LoginError::Unknown);
            }
            Err(error) => return Err(error.into()),
        }
        // The link is stored: what follows must not report the login as failed.
        if let Err(error) = record(
            &self.store.db,
            Some(owner),
            owner,
            "hoyolab_hoyoverse_login",
        )
        .await
        {
            tracing::warn!(error = %error, "HoYoverse login audit row not recorded");
        }
        let redemption_due = crate::dashboard::codes::manual::run_due(&self.store.db, owner)
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(error = %error, "pending codes after a HoYoverse login not read");
                false
            });
        Ok(Linked {
            hoyolab_uid: credentials.claimed_uid().to_owned(),
            newly_linked: expected.is_none(),
            redemption_due,
        })
    }
}
