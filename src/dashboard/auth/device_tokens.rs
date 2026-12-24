//! Device-scoped bearer tokens (`ahdd_…`) for closed-app background push registration,
//! inbox polling, and read-only home-screen widget refreshes.
use super::sessions::{Credential, Identity};
use crate::dashboard::{
    db::entities::{app_device, user},
    error::{Error, Result},
};
use axum::http::Method;
use chrono::{Duration, Utc};
use rand::TryRngCore;
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, sea_query::Expr};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Prefix distinguishing device-scoped tokens from user API tokens (`ahd_`).
pub(in crate::dashboard) const PREFIX: &str = "ahdd_";
const TOUCH_INTERVAL: Duration = Duration::minutes(5);

/// Routes reachable with a device-scoped bearer token; every interactive, mutation,
/// account, passkey, token, and admin endpoint stays strictly session-authenticated.
const GET_ROUTES: [&str; 4] = [
    "/api/v1/me/notifications/app-devices/{id}/inbox",
    "/api/v1/me/notifications/app-devices/{id}/push",
    "/api/v1/game-accounts",
    "/api/v1/game-accounts/{id}/status",
];
const PUSH_ROUTE: &str = "/api/v1/me/notifications/app-devices/{id}/push";

pub(in crate::dashboard) fn permits(method: &Method, route: &str) -> bool {
    if matches!(*method, Method::GET | Method::HEAD) {
        return GET_ROUTES.contains(&route);
    }
    matches!(*method, Method::PUT | Method::DELETE) && route == PUSH_ROUTE
}

/// Mints a 32-byte CSPRNG `ahdd_<base64url>` device token and its 32-byte SHA-256 digest.
pub(in crate::dashboard) fn generate() -> Result<(String, Vec<u8>)> {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| Error::Random)?;
    let encoded = openssl::base64::encode_block(&bytes)
        .replace('+', "-")
        .replace('/', "_")
        .trim_end_matches('=')
        .to_owned();
    let token = format!("{PREFIX}{encoded}");
    let digest = Sha256::digest(token.as_bytes()).to_vec();
    Ok((token, digest))
}

/// Validates the `ahdd_…` shape and returns its hex-encoded SHA-256 digest for `Identity`.
pub(in crate::dashboard) fn hash_hex(presented: &str) -> Result<String> {
    let body = presented.strip_prefix(PREFIX).ok_or(Error::Unauthorized)?;
    if body.len() < 32
        || body.len() > 128
        || !body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(Error::Unauthorized);
    }
    let digest = Sha256::digest(presented.as_bytes());
    Ok(encode_hex(&digest))
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn decode_hex(text: &str) -> Result<Vec<u8>> {
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Unauthorized);
    }
    let mut out = Vec::with_capacity(32);
    for chunk in text.as_bytes().as_chunks::<2>().0 {
        let pair = std::str::from_utf8(chunk).map_err(|_| Error::Unauthorized)?;
        out.push(u8::from_str_radix(pair, 16).map_err(|_| Error::Unauthorized)?);
    }
    Ok(out)
}

pub(in crate::dashboard) struct DeviceTokens;

impl DeviceTokens {
    pub(in crate::dashboard) async fn authenticate(
        db: &impl ConnectionTrait,
        hash_hex: &str,
    ) -> Result<Identity> {
        let digest = decode_hex(hash_hex)?;
        let device = app_device::Entity::find()
            .filter(app_device::Column::TokenHash.eq(digest))
            .one(db)
            .await?
            .ok_or(Error::Unauthorized)?;
        let user = user::Entity::find_by_id(device.user_id)
            .one(db)
            .await?
            .filter(|u| u.active)
            .ok_or(Error::Unauthorized)?;
        Ok(Identity {
            token_hash: hash_hex.to_owned(),
            user,
            credential: Credential::DeviceToken {
                device_id: device.id,
            },
        })
    }

    /// Touches `last_seen_at` at most once every few minutes so active phones stay alive.
    pub(in crate::dashboard) async fn touch(
        db: &impl ConnectionTrait,
        device_id: Uuid,
    ) -> Result<()> {
        let now = Utc::now();
        app_device::Entity::update_many()
            .col_expr(app_device::Column::LastSeenAt, Expr::value(now))
            .filter(app_device::Column::Id.eq(device_id))
            .filter(app_device::Column::LastSeenAt.lt(now - TOUCH_INTERVAL))
            .exec(db)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_tokens_have_prefix_length_and_matching_digest() {
        let (token, digest) = generate().unwrap();
        assert!(token.starts_with(PREFIX));
        assert_eq!(token.len(), PREFIX.len() + 43);
        assert_eq!(digest.len(), 32);
        let hex = hash_hex(&token).unwrap();
        assert_eq!(decode_hex(&hex).unwrap(), digest);
        assert!(hash_hex("ahd_not_a_device_token").is_err());
        assert!(hash_hex("ahdd_short").is_err());
        assert!(hash_hex(&format!("ahdd_{}!", "a".repeat(42))).is_err());
    }

    #[test]
    fn route_allowlist_restricts_device_tokens_to_background_endpoints() {
        for (method, route, allowed) in [
            (
                Method::GET,
                "/api/v1/me/notifications/app-devices/{id}/inbox",
                true,
            ),
            (
                Method::GET,
                "/api/v1/me/notifications/app-devices/{id}/push",
                true,
            ),
            (
                Method::PUT,
                "/api/v1/me/notifications/app-devices/{id}/push",
                true,
            ),
            (
                Method::DELETE,
                "/api/v1/me/notifications/app-devices/{id}/push",
                true,
            ),
            (Method::GET, "/api/v1/game-accounts", true),
            (Method::GET, "/api/v1/game-accounts/{id}/status", true),
            (Method::POST, "/api/v1/me/notifications/app-devices", false),
            (
                Method::DELETE,
                "/api/v1/me/notifications/app-devices/{id}",
                false,
            ),
            (
                Method::POST,
                "/api/v1/me/notifications/app-devices/{id}/token",
                false,
            ),
            (
                Method::POST,
                "/api/v1/me/notifications/app-devices/{id}/test",
                false,
            ),
            (Method::GET, "/api/v1/me", false),
            (Method::GET, "/api/v1/me/notifications", false),
            (Method::PUT, "/api/v1/me/notifications", false),
            (Method::POST, "/api/v1/me/notifications/test", false),
            (Method::PATCH, "/api/v1/game-accounts/{id}", false),
            (Method::POST, "/api/v1/reward-settings/{id}/run", false),
            (Method::GET, "/api/v1/admin/users", false),
        ] {
            assert_eq!(permits(&method, route), allowed, "{method} {route}");
        }
    }
}
