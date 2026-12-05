use super::{resource_history, summary::summarize};
use crate::dashboard::{
    auth::sessions::Identity,
    db::entities::{game_account, game_status_cache, reward_setting},
    error::{Error, Result},
    hoyolab::{
        gateway::{self, Gateway, LiveGateway},
        renewal::{RenewalTarget, Trigger},
        store::CookieStore,
    },
};
use attoshoyodashboard::hoyolab::RecordAccount;
use chrono::{DateTime, Duration, Utc};
use sea_orm::{
    ColumnTrait, EntityTrait, QueryFilter, QueryOrder, Set, TransactionTrait, sea_query::OnConflict,
};
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

const CACHE_VERSION: i32 = 3;
const PRIVATE_RECORD_CODE: &str = "upstream:10102";

pub(in crate::dashboard) struct Games<G: Gateway = LiveGateway> {
    pub(super) store: Arc<CookieStore<G>>,
}

pub(in crate::dashboard) struct GameStatus {
    pub(in crate::dashboard) game_kind: String,
    pub(in crate::dashboard) game_uid: String,
    pub(in crate::dashboard) region: String,
    pub(in crate::dashboard) visible: bool,
    pub(in crate::dashboard) detected: bool,
    pub(in crate::dashboard) payload: Option<Value>,
    pub(in crate::dashboard) fetched_at: Option<DateTime<Utc>>,
    pub(in crate::dashboard) error_code: Option<String>,
    pub(in crate::dashboard) error_at: Option<DateTime<Utc>>,
    pub(in crate::dashboard) stale: bool,
}

impl std::fmt::Debug for GameStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GameStatus")
            .field("game_kind", &self.game_kind)
            .field("region", &self.region)
            .field("visible", &self.visible)
            .field("detected", &self.detected)
            .field("fetched_at", &self.fetched_at)
            .field("error_code", &self.error_code)
            .field("error_at", &self.error_at)
            .field("stale", &self.stale)
            .finish_non_exhaustive()
    }
}

/// Who a status refresh acts for: a signed-in session, or the owner in background work.
#[derive(Clone, Copy)]
pub(super) enum Requester<'a> {
    Session(&'a Identity),
    Owner(Uuid),
}

/// Whether a status refresh may answer from a cache younger than the status TTL.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reuse {
    WithinTtl,
    Never,
}

impl Requester<'_> {
    pub(super) fn owner(self) -> Uuid {
        match self {
            Self::Session(actor) => actor.user.id,
            Self::Owner(owner) => owner,
        }
    }
}

impl<G: Gateway> Games<G> {
    pub(in crate::dashboard) fn new(store: Arc<CookieStore<G>>) -> Self {
        Self { store }
    }

    pub(in crate::dashboard) async fn list(
        &self,
        actor: &Identity,
    ) -> Result<Vec<game_account::Model>> {
        let _operation = self.store.operations.acquire(actor.user.id).await;
        let (link, _) = self.store.ready_link(actor).await?;
        Ok(game_account::Entity::find()
            .filter(game_account::Column::HoyolabAccountId.eq(link.id))
            .order_by_asc(game_account::Column::GameKind)
            .order_by_asc(game_account::Column::GameUid)
            .order_by_asc(game_account::Column::Region)
            .all(&self.store.db)
            .await?)
    }

    pub(in crate::dashboard) async fn set_visible(
        &self,
        actor: &Identity,
        id: Uuid,
        visible: bool,
    ) -> Result<()> {
        let _operation = self.store.operations.acquire(actor.user.id).await;
        let (link, _) = self.store.ready_link(actor).await?;
        let tx = self.store.db.begin().await?;
        let updated = game_account::Entity::update_many()
            .col_expr(
                game_account::Column::Visible,
                sea_orm::sea_query::Expr::value(visible),
            )
            .filter(game_account::Column::Id.eq(id))
            .filter(game_account::Column::HoyolabAccountId.eq(link.id))
            .exec(&tx)
            .await?;
        if updated.rows_affected != 1 {
            return Err(Error::NotFound);
        }
        // A hidden UID keeps no resource history.
        if !visible {
            resource_history::forget(&tx, id).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub(in crate::dashboard) async fn status(
        &self,
        actor: &Identity,
        id: Uuid,
    ) -> Result<GameStatus> {
        self.status_as(Requester::Session(actor), id, Reuse::WithinTtl)
            .await
    }

    /// The same refresh for background work (notifications), authorized by the owner's
    /// current readiness and verified link instead of a session.
    pub(in crate::dashboard) async fn status_for_owner(
        &self,
        owner: Uuid,
        id: Uuid,
    ) -> Result<GameStatus> {
        self.status_as(Requester::Owner(owner), id, Reuse::WithinTtl)
            .await
    }

    /// Background refresh that confirms a projection (the notifier's resource cap): it
    /// asks HoYoLAB even when the cache is younger than the status TTL, but keeps every
    /// other guard (operation lock, verified link, `action_required`, private-record
    /// backoff).
    pub(in crate::dashboard) async fn confirm_for_owner(
        &self,
        owner: Uuid,
        id: Uuid,
    ) -> Result<GameStatus> {
        self.status_as(Requester::Owner(owner), id, Reuse::Never)
            .await
    }

    async fn status_as(&self, who: Requester<'_>, id: Uuid, reuse: Reuse) -> Result<GameStatus> {
        let _operation = self.store.operations.acquire(who.owner()).await;
        let now = Utc::now();
        let (link, mut cookie) = match who {
            Requester::Session(actor) => self.store.ready_link(actor).await?,
            Requester::Owner(owner) => {
                let tx = self.store.db.begin().await?;
                let link = self.store.owner_link_in(&tx, owner).await?;
                tx.commit().await?;
                link
            }
        };
        let account = find_owned_game(&self.store.db, link.id, id)
            .await?
            .ok_or(Error::NotFound)?;
        let cache = game_status_cache::Entity::find_by_id(account.id)
            .one(&self.store.db)
            .await?;

        if !account.visible || !account.detected {
            return Ok(status_from_cache(account, cache.as_ref(), None, false));
        }
        if self.action_required(link.id, &account.game_kind).await? {
            let payload = cache
                .as_ref()
                .filter(|cache| cache.payload_version == CACHE_VERSION)
                .and_then(|cache| cache.payload.clone());
            let mut status = status_from_cache(account, cache.as_ref(), payload, true);
            status.error_code = Some("action_required".into());
            return Ok(status);
        }
        if let Some(cache) = cache
            .as_ref()
            .filter(|cache| private_recently(cache, now, self.store.tuning.status_ttl))
        {
            // A private record only affects this game's status; reward settings stay unchanged.
            let payload = cache.payload.clone();
            return Ok(status_from_cache(account, Some(cache), payload, true));
        }
        if let Some(cache) = cache.as_ref().filter(|cache| {
            reuse == Reuse::WithinTtl && fresh(cache, now, self.store.tuning.status_ttl)
        }) {
            return Ok(status_from_cache(
                account,
                Some(cache),
                cache.payload.clone(),
                false,
            ));
        }

        let game = gateway::game(&account.game_kind)?;
        let record = RecordAccount {
            uid: account.game_uid.clone(),
            server: account.region.clone(),
        };
        let record = &record;
        let fetched = self
            .store
            .renewing(
                RenewalTarget::of(&link),
                &mut cookie,
                Trigger::Read,
                |cookie| async move { self.store.gateway.note(&cookie, game, record).await },
            )
            .await;
        match fetched {
            Ok(raw) => {
                let fetched_at = Utc::now();
                let payload = summarize(game, fetched_at, &raw);
                self.recheck_before_store(who, link.id, link.credential_version, account.id)
                    .await?;
                let row = CacheWrite {
                    fetched_at: Some(fetched_at),
                    updated_at: fetched_at,
                    payload: payload.clone(),
                    error_code: None,
                    error_at: None,
                };
                upsert_cache(&self.store.db, account.id, row).await?;
                // The history reuses this fetch; it never asks upstream itself. The owner's
                // operation lock (also taken by `set_visible`) keeps a hide from racing
                // this write; the hourly cleanup is the backstop.
                if let Some(sample) = payload.as_ref().and_then(|summary| {
                    resource_history::sample_from_summary(&account.game_kind, fetched_at, summary)
                }) {
                    // The history is secondary: a failed snapshot must not fail the status.
                    if let Err(error) =
                        resource_history::record(&self.store.db, account.id, sample).await
                    {
                        tracing::warn!(error = %error, "resource history snapshot not recorded");
                    }
                }
                Ok(GameStatus {
                    game_kind: account.game_kind,
                    game_uid: account.game_uid,
                    region: account.region,
                    visible: account.visible,
                    detected: account.detected,
                    payload,
                    fetched_at: Some(fetched_at),
                    error_code: None,
                    error_at: None,
                    stale: false,
                })
            }
            Err(error) => {
                let error_code = gateway::error_code(&error);
                let error_at = Utc::now();
                let prior_supported = cache
                    .as_ref()
                    .filter(|cache| cache.payload_version == CACHE_VERSION);
                let payload = prior_supported.and_then(|cache| cache.payload.clone());
                let fetched_at = prior_supported.and_then(|cache| cache.fetched_at);
                self.recheck_before_store(who, link.id, link.credential_version, account.id)
                    .await?;
                let row = CacheWrite {
                    fetched_at,
                    updated_at: error_at,
                    payload: payload.clone(),
                    error_code: Some(error_code.clone()),
                    error_at: Some(error_at),
                };
                upsert_cache(&self.store.db, account.id, row).await?;
                if gateway::cookie_invalid(&error) {
                    self.store.mark_cookie_invalid(who.owner()).await?;
                }
                Ok(GameStatus {
                    game_kind: account.game_kind,
                    game_uid: account.game_uid,
                    region: account.region,
                    visible: account.visible,
                    detected: account.detected,
                    payload,
                    fetched_at,
                    error_code: Some(error_code),
                    error_at: Some(error_at),
                    stale: true,
                })
            }
        }
    }

    /// A game whose reward setting needs the user's action is not fetched upstream:
    /// the cached data is shown with the `action_required` code instead.
    pub(super) async fn action_required(&self, link_id: Uuid, game_kind: &str) -> Result<bool> {
        let setting = reward_setting::Entity::find()
            .filter(reward_setting::Column::HoyolabAccountId.eq(link_id))
            .filter(reward_setting::Column::GameKind.eq(game_kind))
            .one(&self.store.db)
            .await?;
        Ok(setting.is_some_and(|setting| setting.auth_status == "action_required"))
    }

    /// Before a fetched result is stored: the link, its credential version and the
    /// account's visibility must still be the ones the fetch was authorized for.
    pub(super) async fn recheck_before_store(
        &self,
        who: Requester<'_>,
        link_id: Uuid,
        credential_version: i64,
        game_id: Uuid,
    ) -> Result<()> {
        let tx = self.store.db.begin().await?;
        let owner = match who {
            Requester::Session(actor) => self.store.actor_locked(&tx, actor).await?.user.id,
            Requester::Owner(owner) => owner,
        };
        let (fresh_link, _) = self.store.owner_link_in(&tx, owner).await?;
        if fresh_link.id != link_id || fresh_link.credential_version != credential_version {
            return Err(Error::Forbidden);
        }
        let account = find_owned_game(&tx, fresh_link.id, game_id)
            .await?
            .ok_or(Error::NotFound)?;
        if !account.visible || !account.detected {
            return Err(Error::Forbidden);
        }
        tx.commit().await?;
        Ok(())
    }
}

pub(super) async fn find_owned_game<C>(
    db: &C,
    link_id: Uuid,
    id: Uuid,
) -> Result<Option<game_account::Model>>
where
    C: sea_orm::ConnectionTrait,
{
    Ok(game_account::Entity::find()
        .filter(game_account::Column::Id.eq(id))
        .filter(game_account::Column::HoyolabAccountId.eq(link_id))
        .one(db)
        .await?)
}

fn fresh(cache: &game_status_cache::Model, now: DateTime<Utc>, ttl: Duration) -> bool {
    cache.payload_version == CACHE_VERSION
        && cache.payload.is_some()
        && cache.fetched_at.is_some_and(|fetched_at| {
            let age = now.signed_duration_since(fetched_at);
            age >= Duration::zero() && age <= ttl
        })
}

/// Backs off repeated note fetches after a private-record retcode without a sticky state.
fn private_recently(cache: &game_status_cache::Model, now: DateTime<Utc>, ttl: Duration) -> bool {
    cache.payload_version == CACHE_VERSION
        && cache.error_code.as_deref() == Some(PRIVATE_RECORD_CODE)
        && cache.error_at.is_some_and(|error_at| {
            let age = now.signed_duration_since(error_at);
            age >= Duration::zero() && age <= ttl
        })
}

fn status_from_cache(
    account: game_account::Model,
    cache: Option<&game_status_cache::Model>,
    payload: Option<Value>,
    stale: bool,
) -> GameStatus {
    let supported = cache.filter(|cache| cache.payload_version == CACHE_VERSION);
    GameStatus {
        game_kind: account.game_kind,
        game_uid: account.game_uid,
        region: account.region,
        visible: account.visible,
        detected: account.detected,
        payload,
        fetched_at: supported.and_then(|cache| cache.fetched_at),
        error_code: supported.and_then(|cache| cache.error_code.clone()),
        error_at: supported.and_then(|cache| cache.error_at),
        stale,
    }
}

struct CacheWrite {
    fetched_at: Option<DateTime<Utc>>,
    updated_at: DateTime<Utc>,
    payload: Option<Value>,
    error_code: Option<String>,
    error_at: Option<DateTime<Utc>>,
}

async fn upsert_cache(
    db: &impl sea_orm::ConnectionTrait,
    game_account_id: Uuid,
    write: CacheWrite,
) -> Result<()> {
    use game_status_cache::Column;
    game_status_cache::Entity::insert(game_status_cache::ActiveModel {
        game_account_id: Set(game_account_id),
        fetched_at: Set(write.fetched_at),
        updated_at: Set(write.updated_at),
        payload: Set(write.payload),
        payload_version: Set(CACHE_VERSION),
        error_code: Set(write.error_code),
        error_at: Set(write.error_at),
    })
    .on_conflict(
        OnConflict::column(Column::GameAccountId)
            .update_columns([
                Column::FetchedAt,
                Column::UpdatedAt,
                Column::Payload,
                Column::PayloadVersion,
                Column::ErrorCode,
                Column::ErrorAt,
            ])
            .to_owned(),
    )
    .exec_without_returning(db)
    .await?;
    Ok(())
}
