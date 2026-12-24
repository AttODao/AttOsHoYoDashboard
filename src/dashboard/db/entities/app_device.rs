//! An app installation registered for notifications.
use sea_orm::entity::prelude::*;

#[derive(Clone, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "app_devices")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub user_id: Uuid,
    pub created_at: DateTimeUtc,
    pub last_seen_at: DateTimeUtc,
    /// Sealed UnifiedPush (Web Push) subscription; `None` means the installation only polls.
    pub push_subscription: Option<Vec<u8>>,
    /// SHA-256 digest of the device-scoped bearer token (`ahdd_…`); `None` until minted or after revocation.
    pub token_hash: Option<Vec<u8>>,
    /// Sanitized error code from the latest failed push attempt; cleared on success.
    pub push_error: Option<String>,
    /// Last time a push service accepted a message (2xx) for this installation.
    pub push_ok_at: Option<DateTimeUtc>,
}

impl std::fmt::Debug for Model {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppDevice")
            .field("id", &self.id)
            .field("user_id", &self.user_id)
            .field("created_at", &self.created_at)
            .field("last_seen_at", &self.last_seen_at)
            .finish_non_exhaustive()
    }
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}
