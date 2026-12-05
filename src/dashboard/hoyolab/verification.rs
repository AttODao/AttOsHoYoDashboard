//! Fresh upstream identity consistency and role synchronization; claims alone are not proof.
use super::{
    credentials::Credentials,
    gateway::{self, Gateway},
    renewal::{RenewalTarget, Trigger},
    store::CookieStore,
};
use crate::dashboard::{
    auth::{accounts::record, sessions::Identity},
    db::entities::{game_account, hoyolab_account, reward_guard, reward_setting},
    error::{Error, Result},
};
use attoshoyodashboard::models::account::Account;
use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseTransaction, EntityTrait, IntoActiveModel, QueryFilter,
    Set, SqlErr, TransactionTrait, sea_query::OnConflict,
};
use std::collections::HashSet;
use uuid::Uuid;

impl<G: Gateway> CookieStore<G> {
    pub(in crate::dashboard) async fn verify(&self, actor: &Identity) -> Result<()> {
        let _operation = self.operations.acquire(actor.user.id).await;
        let tx = self.db.begin().await?;
        self.actor_locked(&tx, actor).await?;
        let row = hoyolab_account::Entity::find()
            .filter(hoyolab_account::Column::OwnerUserId.eq(actor.user.id))
            .one(&tx)
            .await?
            .ok_or(Error::InitialSetupRequired)?;
        let cookie = self.key.open(
            actor.user.id,
            row.hoyolab_uid.as_deref(),
            row.sealed_credentials()?,
        )?;
        tx.commit().await?;
        // The same Cookie again: a redemption pause stays until the owner acts.
        let result = self
            .accept_verified(actor, &cookie, row.hoyolab_uid.as_deref(), false)
            .await;
        // Rejected stored tokens of a verified binding: renew once and verify the fresh ones.
        match result {
            Err(Error::Upstream(error))
                if gateway::cookie_invalid(&error) && row.hoyolab_uid.is_some() =>
            {
                match self
                    .renew(RenewalTarget::of(&row), &cookie, Trigger::Read)
                    .await
                {
                    Some(fresh) => {
                        self.accept_verified(actor, &fresh, row.hoyolab_uid.as_deref(), false)
                            .await
                    }
                    None => Err(Error::Upstream(error)),
                }
            }
            other => other,
        }
    }

    /// `submitted` is true when `cookie` is a newly submitted Cookie (which ends a
    /// redemption pause), false when the stored Cookie is verified again.
    pub(super) async fn accept_verified(
        &self,
        actor: &Identity,
        cookie: &Credentials,
        expected: Option<&str>,
        submitted: bool,
    ) -> Result<()> {
        // Account identity protocol is currently a v2 ltoken candidate only.
        if !cookie.as_str().starts_with("ltoken_v2=") {
            return Err(Error::Invalid(
                "v2 ltoken credentials are required for identity verification",
            ));
        }
        // Reject a conflicting replacement claim before upstream I/O; a matching claim
        // still requires both fresh identity responses below, never serving as proof.
        if expected.is_some_and(|uid| uid != cookie.claimed_uid()) {
            return Err(Error::Forbidden);
        }
        let (account_uid, community_uid) = self.gateway.identity(cookie).await?;
        if account_uid != community_uid || account_uid != cookie.claimed_uid() {
            return Err(Error::Forbidden);
        }
        if expected.is_some_and(|uid| uid != account_uid) {
            return Err(Error::Forbidden);
        }
        let tx = self.db.begin().await?;
        self.actor_locked(&tx, actor).await?;
        tx.commit().await?;
        let roles = self.gateway.roles(cookie).await?;
        validate_roles(&roles)?;
        let tx = self.db.begin().await?;
        self.actor_locked(&tx, actor).await?;
        let row = match hoyolab_account::Entity::find()
            .filter(hoyolab_account::Column::OwnerUserId.eq(actor.user.id))
            .one(&tx)
            .await?
        {
            Some(row) => row,
            // A HoYoverse login links a user who has no link row yet: the row appears only
            // now, after both identity checks, so a failed check leaves nothing behind.
            None if expected.is_none() && submitted => {
                self.pending_row(&tx, actor.user.id, cookie).await?
            }
            None => return Err(Error::InitialSetupRequired),
        };
        if row.hoyolab_uid.as_deref() != expected {
            return Err(Error::Forbidden);
        }
        let version = row
            .credential_version
            .checked_add(1)
            .ok_or(Error::Internal)?;
        let mut row = row.into_active_model();
        row.hoyolab_uid = Set(Some(account_uid.clone()));
        row.encrypted_credentials = Set(Some(self.key.seal(
            actor.user.id,
            Some(&account_uid),
            cookie,
        )?));
        row.credential_version = Set(version);
        row.auth_status = Set("verified".into());
        row.updated_at = Set(Utc::now());
        row.verified_at = Set(Some(Utc::now()));
        // The Cookie decides whether codes can be redeemed; a pause for the owner's action
        // ends only with a newly submitted Cookie.
        let redeemable = cookie.redemption().is_some();
        row.redemption_credentials = Set(redeemable);
        row.renewal_credentials = Set(cookie.has_renewal());
        // A refused stoken stays on record until new credentials are submitted.
        // New credentials start without a renewal of their own.
        if submitted {
            row.renewal_rejected_at = Set(None);
            row.renewed_at = Set(None);
        }
        let row = row.update(&tx).await.map_err(|e| {
            if matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) {
                Error::Forbidden
            } else {
                Error::Database(e)
            }
        })?;
        apply_roles(&tx, row.id, &roles).await?;
        if submitted {
            crate::dashboard::codes::ledger::reopen_in(&tx, row.id, Utc::now()).await?;
        }
        if !redeemable {
            crate::dashboard::codes::settings::auto_to_notify_in(&tx, row.id).await?;
        }
        for kind in ["genshin", "starrail"] {
            let setting = reward_setting::Entity::find()
                .filter(reward_setting::Column::HoyolabAccountId.eq(row.id))
                .filter(reward_setting::Column::GameKind.eq(kind))
                .one(&tx)
                .await?;
            if let Some(setting) = setting {
                let next = if setting.enabled {
                    Some(crate::dashboard::rewards::schedule::next_due(
                        Utc::now(),
                        &setting.local_time,
                        self.timezone,
                    )?)
                } else {
                    None
                };
                let mut setting = setting.into_active_model();
                setting.auth_status = Set("ready".into());
                setting.next_run_at = Set(next);
                setting.update(&tx).await?;
            } else {
                let id = Uuid::new_v4();
                reward_setting::ActiveModel {
                    id: Set(id),
                    hoyolab_account_id: Set(row.id),
                    game_kind: Set(kind.into()),
                    enabled: Set(false),
                    local_time: Set("06:00".into()),
                    auth_status: Set("ready".into()),
                    next_run_at: Set(None),
                }
                .insert(&tx)
                .await?;
                reward_guard::ActiveModel {
                    setting_id: Set(id),
                    post_may_have_happened: Set(false),
                    updated_at: Set(Utc::now()),
                }
                .insert(&tx)
                .await?;
            }
        }
        record(
            &tx,
            Some(actor.user.id),
            actor.user.id,
            "hoyolab_cookie_verified",
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
    /// The unverified row a Cookie submission would have stored first, inserted inside
    /// the caller's transaction just before it is verified.
    async fn pending_row(
        &self,
        tx: &DatabaseTransaction,
        owner: Uuid,
        cookie: &Credentials,
    ) -> Result<hoyolab_account::Model> {
        let now = Utc::now();
        Ok(hoyolab_account::ActiveModel {
            id: Set(Uuid::new_v4()),
            owner_user_id: Set(owner),
            hoyolab_uid: Set(None),
            encrypted_credentials: Set(Some(self.key.seal(owner, None, cookie)?)),
            credential_version: Set(1),
            auth_status: Set("pending_verification".to_owned()),
            created_at: Set(now),
            updated_at: Set(now),
            verified_at: Set(None),
            redemption_credentials: Set(cookie.redemption().is_some()),
            redemption_action: Set(None),
            redemption_action_at: Set(None),
            renewal_credentials: Set(cookie.has_renewal()),
            renewal_rejected_at: Set(None),
            renewed_at: Set(None),
        }
        .insert(tx)
        .await?)
    }

    pub(in crate::dashboard) async fn sync(&self, actor: &Identity) -> Result<()> {
        let _operation = self.operations.acquire(actor.user.id).await;
        let (row, mut cookie) = self.ready_link(actor).await?;
        let roles = self
            .renewing(
                RenewalTarget::of(&row),
                &mut cookie,
                Trigger::Read,
                |cookie| async move { self.gateway.roles(&cookie).await },
            )
            .await
            .map_err(Error::from)?;
        validate_roles(&roles)?;
        let tx = self.db.begin().await?;
        self.actor_locked(&tx, actor).await?;
        let (fresh, _) = self.owner_link_in(&tx, actor.user.id).await?;
        if fresh.id != row.id || fresh.credential_version != row.credential_version {
            return Err(Error::Forbidden);
        }
        apply_roles(&tx, row.id, &roles).await?;
        tx.commit().await?;
        Ok(())
    }
}
fn validate_roles(roles: &[Account]) -> Result<()> {
    if roles.len() > 256 {
        return Err(Error::Invalid("too many upstream game accounts"));
    }
    for role in roles
        .iter()
        .filter(|role| matches!(role.game_biz.as_str(), "hk4e_global" | "hkrpg_global"))
    {
        if role
            .game_uid
            .parse::<u64>()
            .ok()
            .filter(|uid| *uid > 0)
            .is_none()
            || role.region.is_empty()
            || role.region.len() > 64
            || !role
                .region
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(Error::Invalid("invalid upstream game account"));
        }
    }
    Ok(())
}
async fn apply_roles(tx: &DatabaseTransaction, link: Uuid, roles: &[Account]) -> Result<()> {
    use game_account::Column;
    use sea_orm::sea_query::Expr;
    game_account::Entity::update_many()
        .col_expr(game_account::Column::Detected, Expr::value(false))
        .filter(game_account::Column::HoyolabAccountId.eq(link))
        .exec(tx)
        .await?;
    let mut seen = HashSet::new();
    for role in roles {
        let kind = match role.game_biz.as_str() {
            "hk4e_global" => "genshin",
            "hkrpg_global" => "starrail",
            _ => continue,
        };
        let uid = role
            .game_uid
            .parse::<u64>()
            .map_err(|_| Error::Invalid("invalid game UID"))?
            .to_string();
        if !seen.insert((kind, uid.clone(), role.region.clone())) {
            continue;
        }
        game_account::Entity::insert(game_account::ActiveModel {
            id: Set(Uuid::new_v4()),
            hoyolab_account_id: Set(link),
            game_kind: Set(kind.into()),
            game_uid: Set(uid),
            region: Set(role.region.clone()),
            visible: Set(false),
            detected: Set(true),
            last_detected_at: Set(Utc::now()),
        })
        .on_conflict(
            OnConflict::columns([
                Column::HoyolabAccountId,
                Column::GameKind,
                Column::GameUid,
                Column::Region,
            ])
            .update_columns([Column::Detected, Column::LastDetectedAt])
            .to_owned(),
        )
        .exec_without_returning(tx)
        .await?;
    }
    Ok(())
}
