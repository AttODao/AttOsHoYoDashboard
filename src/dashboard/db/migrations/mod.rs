//! Ordered migration registry; names and schema live in their individual migrations.
mod account_activity;
mod api_tokens;
mod app_device_closed_push;
mod app_device_push;
mod app_notification_events;
mod app_notifications;
mod code_redemption;
mod dashboard_games;
mod game_calendar_cache;
mod game_challenge_cache;
mod hoyolab_accounts;
mod hoyolab_cookie_removal;
mod hoyolab_renewal;
mod hoyolab_renewed_at;
mod initial_accounts;
mod notifications;
mod passkeys;
mod redemption_bulk_source;
mod redemption_codes;
mod redemption_no_game_account;
mod remove_web_push;
mod resource_history;

use sea_orm_migration::prelude::*;

pub(super) struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(initial_accounts::InitialAccounts),
            Box::new(passkeys::Passkeys),
            Box::new(hoyolab_accounts::HoyolabAccounts),
            Box::new(dashboard_games::DashboardGames),
            Box::new(hoyolab_cookie_removal::HoyolabCookieRemoval),
            Box::new(account_activity::AccountActivity),
            Box::new(notifications::Notifications),
            Box::new(api_tokens::ApiTokens),
            Box::new(app_notifications::AppNotifications),
            Box::new(remove_web_push::RemoveWebPush),
            Box::new(app_notification_events::AppNotificationEvents),
            Box::new(game_challenge_cache::GameChallengeCache),
            Box::new(app_device_push::AppDevicePush),
            Box::new(game_calendar_cache::GameCalendarCache),
            Box::new(resource_history::ResourceHistory),
            Box::new(redemption_codes::RedemptionCodes),
            Box::new(code_redemption::CodeRedemption),
            Box::new(redemption_no_game_account::RedemptionNoGameAccount),
            Box::new(redemption_bulk_source::RedemptionBulkSource),
            Box::new(hoyolab_renewal::HoyolabRenewal),
            Box::new(hoyolab_renewed_at::HoyolabRenewedAt),
            Box::new(app_device_closed_push::AppDeviceClosedPush),
        ]
    }
}
