//! When a stored `stoken` last renewed the link's tokens (`renewed_at`), shown on the
//! HoYoLAB link tab as the last automatic renewal. New credentials (a Cookie, a HoYoverse
//! login) and removing the `stoken` clear it.
use sea_orm_migration::prelude::*;

pub(super) struct HoyolabRenewedAt;
impl MigrationName for HoyolabRenewedAt {
    fn name(&self) -> &str {
        "m20261205_000021_hoyolab_renewed_at"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for HoyolabRenewedAt {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE hoyolab_accounts ADD COLUMN renewed_at timestamptz NULL",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("ALTER TABLE hoyolab_accounts DROP COLUMN renewed_at")
            .await?;
        Ok(())
    }
}
