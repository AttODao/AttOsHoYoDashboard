//! Token renewal from a stored `stoken`: whether a link's sealed credentials carry one
//! (`renewal_credentials`, like `redemption_credentials`) and when HoYoverse last refused
//! it (`renewal_rejected_at`; the stoken is then dropped and the remedy is a new HoYoverse
//! login).
use sea_orm_migration::prelude::*;

pub(super) struct HoyolabRenewal;
impl MigrationName for HoyolabRenewal {
    fn name(&self) -> &str {
        "m20261205_000020_hoyolab_renewal"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for HoyolabRenewal {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE hoyolab_accounts \
                 ADD COLUMN renewal_credentials boolean NOT NULL DEFAULT false, \
                 ADD COLUMN renewal_rejected_at timestamptz NULL, \
                 ADD CONSTRAINT hoyolab_accounts_renewal_check CHECK \
                 (NOT (renewal_credentials AND renewal_rejected_at IS NOT NULL))",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE hoyolab_accounts \
                 DROP CONSTRAINT hoyolab_accounts_renewal_check, \
                 DROP COLUMN renewal_rejected_at, \
                 DROP COLUMN renewal_credentials",
            )
            .await?;
        Ok(())
    }
}
