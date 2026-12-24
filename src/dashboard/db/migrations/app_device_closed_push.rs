//! Closed-app push hardening: device-scoped bearer token hashes and server-side push health.
use sea_orm_migration::prelude::*;

pub(super) struct AppDeviceClosedPush;
impl MigrationName for AppDeviceClosedPush {
    fn name(&self) -> &str {
        "m20261224_000022_app_device_closed_push"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for AppDeviceClosedPush {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared(
            "ALTER TABLE app_devices \
             ADD COLUMN token_hash bytea NULL, \
             ADD COLUMN push_error text NULL, \
             ADD COLUMN push_ok_at timestamptz NULL",
        )
        .await?;
        db.execute_unprepared(
            "CREATE UNIQUE INDEX app_devices_token_hash_idx \
             ON app_devices (token_hash) WHERE token_hash IS NOT NULL",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared("DROP INDEX IF EXISTS app_devices_token_hash_idx")
            .await?;
        db.execute_unprepared(
            "ALTER TABLE app_devices \
             DROP COLUMN push_ok_at, \
             DROP COLUMN push_error, \
             DROP COLUMN token_hash",
        )
        .await?;
        Ok(())
    }
}
