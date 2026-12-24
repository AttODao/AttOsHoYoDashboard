//! App delivery: registered app installations pull the notices the web channels get.
//!
//! Each installation polls its user's inbox with its session cookie and shows new entries
//! as native notifications. Installations with a UnifiedPush subscription are also woken
//! when an entry arrives (`push.rs`); the poll stays as the fallback.
use super::{Notice, channel::Notifications, messages::render};
use crate::dashboard::{
    auth::{
        accounts::require_ready,
        device_tokens,
        sessions::{Identity, Sessions},
    },
    db::entities::{app_device, app_notification, hoyolab_account},
    error::{Error, Result},
    hoyolab::renewal::Remedy,
};
use chrono::{DateTime, Duration, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect, Set,
};
use serde::Serialize;
use uuid::Uuid;

const MAX_DEVICES: u64 = 10;
/// Entries returned by one inbox read; the cursor lets the device fetch the rest.
const PAGE: u64 = 50;
/// Undelivered entries older than this are dropped, like a push service's TTL.
const KEEP_ENTRIES: i64 = 3;
/// Installations that have not polled for this long stop receiving (and costing) notices.
const KEEP_DEVICES: i64 = 30;

/// The app screen for a notice, as the web path the app maps to its page.
pub(super) fn target(kind: &str) -> &'static str {
    match kind {
        "reward_failed" | "reward_claimed" => "/settings/bonus",
        "cookie_invalid" => "/settings/link",
        "signed_in" | "sign_in_failed" => "/settings/security",
        "test" => "/settings/notifications",
        // The "Codes" settings tab; until the app has it, the app opens the dashboard.
        "code_available" | "code_redeemed" | "code_action_required" => "/settings/codes",
        _ => "/dashboard",
    }
}

/// Notices whose remedy is fixing the HoYoLAB link.
fn remedied(kind: &str) -> bool {
    matches!(kind, "cookie_invalid" | "code_action_required")
}

#[derive(Serialize)]
pub(in crate::dashboard) struct DeviceView {
    id: Uuid,
    /// Read position: entries stored before registration are not shown.
    cursor: i64,
    /// One-time device-scoped bearer token (`ahdd_…`) for closed-app background calls.
    device_token: String,
}

#[derive(Serialize)]
pub(in crate::dashboard) struct DeviceTokenView {
    /// One-time device-scoped bearer token (`ahdd_…`) for in-place upgrades or rotation.
    device_token: String,
}

#[derive(Serialize)]
pub(in crate::dashboard) struct InboxEntry {
    id: i64,
    kind: String,
    /// Replaces an earlier notification with the same tag (the deduplication key).
    tag: String,
    title: String,
    body: String,
    url: String,
    created_at: DateTime<Utc>,
    /// For Cookie and redemption-pause notices: what fixes the link now
    /// (`hoyoverse_login` or `cookie`, as `GET /me/hoyolab` says), null once it works.
    remedy: Option<&'static str>,
}

#[derive(Serialize)]
pub(in crate::dashboard) struct InboxView {
    items: Vec<InboxEntry>,
    cursor: i64,
    /// More entries follow after `cursor`.
    more: bool,
}

impl Notifications {
    pub(super) async fn app_ready(&self, actor: &Identity) -> Result<Identity> {
        let fresh = Sessions::authenticate(&self.db, &actor.token_hash).await?;
        require_ready(&fresh.user)?;
        Ok(fresh)
    }

    async fn newest_entry(&self, user: Uuid) -> Result<i64> {
        Ok(app_notification::Entity::find()
            .filter(app_notification::Column::UserId.eq(user))
            .order_by_desc(app_notification::Column::Id)
            .one(&self.db)
            .await?
            .map_or(0, |row| row.id))
    }

    pub(in crate::dashboard) async fn register_app_device(
        &self,
        actor: &Identity,
    ) -> Result<DeviceView> {
        let fresh = self.app_ready(actor).await?;
        let count = app_device::Entity::find()
            .filter(app_device::Column::UserId.eq(fresh.user.id))
            .count(&self.db)
            .await?;
        if count >= MAX_DEVICES {
            return Err(Error::Invalid("too many app devices"));
        }
        let now = Utc::now();
        let (device_token, token_hash) = device_tokens::generate()?;
        let row = app_device::ActiveModel {
            id: Set(Uuid::new_v4()),
            user_id: Set(fresh.user.id),
            created_at: Set(now),
            last_seen_at: Set(now),
            push_subscription: Set(None),
            token_hash: Set(Some(token_hash)),
            push_error: Set(None),
            push_ok_at: Set(None),
        }
        .insert(&self.db)
        .await?;
        Ok(DeviceView {
            id: row.id,
            cursor: self.newest_entry(fresh.user.id).await?,
            device_token,
        })
    }

    /// Mints (or rotates) a device-scoped bearer token for an existing installation; session-only.
    pub(in crate::dashboard) async fn mint_app_device_token(
        &self,
        actor: &Identity,
        device: Uuid,
    ) -> Result<DeviceTokenView> {
        let fresh = self.app_ready(actor).await?;
        let (device_token, token_hash) = device_tokens::generate()?;
        let updated = app_device::Entity::update_many()
            .col_expr(
                app_device::Column::TokenHash,
                sea_orm::sea_query::Expr::value(Some(token_hash)),
            )
            .col_expr(
                app_device::Column::LastSeenAt,
                sea_orm::sea_query::Expr::value(Utc::now()),
            )
            .filter(app_device::Column::Id.eq(device))
            .filter(app_device::Column::UserId.eq(fresh.user.id))
            .exec(&self.db)
            .await?;
        if updated.rows_affected == 0 {
            return Err(Error::NotFound);
        }
        Ok(DeviceTokenView { device_token })
    }

    pub(in crate::dashboard) async fn unregister_app_device(
        &self,
        actor: &Identity,
        device: Uuid,
    ) -> Result<()> {
        let fresh = self.app_ready(actor).await?;
        app_device::Entity::delete_many()
            .filter(app_device::Column::Id.eq(device))
            .filter(app_device::Column::UserId.eq(fresh.user.id))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Entries after `after` for the actor's own registered device; marks it as seen.
    pub(in crate::dashboard) async fn app_inbox(
        &self,
        actor: &Identity,
        device: Uuid,
        after: i64,
    ) -> Result<InboxView> {
        let own = self.own_device_scoped(actor, device).await?;
        app_device::Entity::update_many()
            .col_expr(
                app_device::Column::LastSeenAt,
                sea_orm::sea_query::Expr::value(Utc::now()),
            )
            .filter(app_device::Column::Id.eq(own.id))
            .filter(app_device::Column::UserId.eq(own.user_id))
            .exec(&self.db)
            .await?;
        let mut rows = app_notification::Entity::find()
            .filter(app_notification::Column::UserId.eq(own.user_id))
            .filter(app_notification::Column::Id.gt(after))
            .order_by_asc(app_notification::Column::Id)
            .limit(PAGE + 1)
            .all(&self.db)
            .await?;
        let more = rows.len() as u64 > PAGE;
        rows.truncate(PAGE as usize);
        let cursor = rows.last().map_or(after.max(0), |row| row.id);
        // The remedy is read from the link as it is now, once per page.
        let remedy = if rows.iter().any(|row| remedied(&row.kind)) {
            hoyolab_account::Entity::find()
                .filter(hoyolab_account::Column::OwnerUserId.eq(own.user_id))
                .one(&self.db)
                .await?
                .as_ref()
                .and_then(Remedy::of)
                .map(Remedy::label)
        } else {
            None
        };
        Ok(InboxView {
            items: rows
                .into_iter()
                .map(|row| InboxEntry {
                    remedy: remedy.filter(|_| remedied(&row.kind)),
                    id: row.id,
                    kind: row.kind,
                    tag: row.tag,
                    title: row.title,
                    body: row.body,
                    url: row.url,
                    created_at: row.created_at,
                })
                .collect(),
            cursor,
            more,
        })
    }

    pub(super) async fn has_app_device(&self, user: Uuid) -> Result<bool> {
        Ok(app_device::Entity::find()
            .filter(app_device::Column::UserId.eq(user))
            .count(&self.db)
            .await?
            > 0)
    }

    pub(super) async fn insert_app_notification(
        &self,
        user: Uuid,
        notice: &Notice,
        language: &str,
    ) -> Result<app_notification::Model> {
        let (title, body) = render(notice, language);
        Ok(app_notification::ActiveModel {
            user_id: Set(user),
            kind: Set(notice.kind.to_owned()),
            tag: Set(truncate(&notice.key, 200)),
            title: Set(truncate(&title, 200)),
            body: Set(truncate(&body, 1000)),
            url: Set(target(notice.kind).to_owned()),
            created_at: Set(Utc::now()),
            ..Default::default()
        }
        .insert(&self.db)
        .await?)
    }

    /// Queues a notice for the user's app installations and sends direct encrypted pushes;
    /// false when none is registered.
    pub(super) async fn send_to_app(
        &self,
        user: Uuid,
        notice: &Notice,
        language: &str,
    ) -> Result<bool> {
        if !self.has_app_device(user).await? {
            return Ok(false);
        }
        let entry = self.insert_app_notification(user, notice, language).await?;
        self.push_notice_to_app(user, &entry).await;
        Ok(true)
    }

    /// Drops old inbox entries and installations that stopped polling.
    pub(super) async fn cleanup_app(&self, now: DateTime<Utc>) -> Result<()> {
        app_notification::Entity::delete_many()
            .filter(app_notification::Column::CreatedAt.lt(now - Duration::days(KEEP_ENTRIES)))
            .exec(&self.db)
            .await?;
        app_device::Entity::delete_many()
            .filter(app_device::Column::LastSeenAt.lt(now - Duration::days(KEEP_DEVICES)))
            .exec(&self.db)
            .await?;
        Ok(())
    }
}

fn truncate(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_open_the_screen_that_handles_them() {
        assert_eq!(target("reward_failed"), "/settings/bonus");
        assert_eq!(target("reward_claimed"), "/settings/bonus");
        assert_eq!(target("cookie_invalid"), "/settings/link");
        assert_eq!(target("signed_in"), "/settings/security");
        assert_eq!(target("sign_in_failed"), "/settings/security");
        assert_eq!(target("test"), "/settings/notifications");
        assert_eq!(target("code_available"), "/settings/codes");
        assert_eq!(target("code_redeemed"), "/settings/codes");
        assert_eq!(target("code_action_required"), "/settings/codes");
        for kind in [
            "resource_near_cap",
            "resource_full",
            "expeditions_done",
            "transformer_ready",
            "daily_unfinished",
            "weekly_unfinished",
        ] {
            assert_eq!(target(kind), "/dashboard", "{kind}");
        }
        assert_eq!(truncate("あいう", 2), "あい");
    }
}
