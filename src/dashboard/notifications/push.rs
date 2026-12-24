//! UnifiedPush delivery to app installations: Web Push requests (RFC 8030) with
//! aes128gcm payloads (RFC 8291) and VAPID (RFC 8292), using OpenSSL.
//!
//! Each push carries the encrypted notice (or silent dismiss) directly so closed or off-VPN
//! Android devices display or clear notifications immediately without polling the origin first.
//! The inbox (`app.rs`) stays populated as a fallback and catch-up log. Endpoints are
//! user-supplied, so they follow the Webhook URL rules and are sealed like Webhook URLs.
use super::{
    channel::Notifications,
    delivery::validate_public_https_url,
    secret::{self, Purpose},
};
use crate::dashboard::{
    auth::{
        accounts::require_ready,
        sessions::{Credential, Identity, reauthenticate},
    },
    db::entities::{app_device, app_notification},
    error::{Error, Result},
    hoyolab::credentials::CookieKey,
};
use chrono::{DateTime, Utc};
use openssl::{
    bn::{BigNum, BigNumContext},
    derive::Deriver,
    ec::{EcGroup, EcKey, EcPoint, PointConversionForm},
    ecdsa::EcdsaSig,
    hash::{MessageDigest, hash},
    nid::Nid,
    pkey::{PKey, Private},
    sign::Signer,
    symm::{Cipher, encrypt_aead},
};
use rand::TryRngCore;
use reqwest::{Client, Url};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, sea_query::Expr};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

const VAPID_PURPOSE: &[u8] = b"attoshoyodashboard:app-push-vapid:v1";
const RECORD_SIZE: u32 = 4096;
/// Safe plaintext cap well below the 4096-byte RFC 8291 single-record limit.
const MAX_PLAINTEXT_BYTES: usize = 3000;
/// UnifiedPush endpoints are at most 1000 bytes.
const MAX_ENDPOINT: usize = 1000;
/// TTL for regular notifications (24h).
const TTL_NOTICE_SECONDS: &str = "86400";
/// TTL for silent dismisses and live test probes (1h).
const TTL_EPHEMERAL_SECONDS: &str = "3600";
/// Minimum spacing before a new notice bypasses an active failure backoff.
const NEW_NOTICE_BYPASS_MIN_GAP: Duration = Duration::from_secs(5);
const BACKOFF_STEPS_SECS: [u64; 6] = [5, 15, 45, 120, 300, 900];

/// Semantic Android notification channel for a notice kind.
pub(super) fn channel_for_kind(kind: &str) -> &'static str {
    match kind {
        "resource_near_cap"
        | "resource_full"
        | "expeditions_done"
        | "transformer_ready"
        | "daily_unfinished"
        | "weekly_unfinished"
        | "realm_currency_full" => "ahd_ch_game",
        _ => "ahd_ch_account",
    }
}

/// RFC 8030 §5.4 Topic header: 32 URL-safe base64 characters derived from the notice subject.
pub(super) fn topic(subject: &str) -> String {
    let digest = Sha256::digest(subject.as_bytes());
    b64url(&digest[..24])
}

/// Encrypted direct payload carried inside a Web Push message.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct DirectPayload {
    #[serde(rename = "type")]
    pub(super) kind_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) id: Option<i64>,
    pub(super) kind: String,
    pub(super) subject: String,
    pub(super) channel: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) link: Option<String>,
    pub(super) dismiss: bool,
}

impl DirectPayload {
    pub(super) fn notice(entry: &app_notification::Model) -> Self {
        Self {
            kind_type: "notice".to_owned(),
            id: Some(entry.id),
            kind: entry.kind.clone(),
            subject: entry.tag.clone(),
            channel: channel_for_kind(&entry.kind).to_owned(),
            title: Some(entry.title.clone()),
            body: Some(entry.body.clone()),
            link: Some(entry.url.clone()),
            dismiss: false,
        }
    }

    pub(super) fn dismiss(subject: &str) -> Self {
        Self {
            kind_type: "notice".to_owned(),
            id: None,
            kind: "dismiss".to_owned(),
            subject: subject.to_owned(),
            channel: "ahd_ch_game".to_owned(),
            title: None,
            body: None,
            link: None,
            dismiss: true,
        }
    }

    /// Serializes to UTF-8 JSON guaranteed to stay within `MAX_PLAINTEXT_BYTES`.
    pub(super) fn encode(&self) -> Vec<u8> {
        let raw = serde_json::to_vec(self).unwrap_or_else(|_| br#"{"type":"inbox"}"#.to_vec());
        if raw.len() <= MAX_PLAINTEXT_BYTES {
            return raw;
        }
        let mut trimmed = self.clone();
        if let Some(body) = &mut trimmed.body {
            *body = truncate_bytes(body, 600);
        }
        if let Some(title) = &mut trimmed.title {
            *title = truncate_bytes(title, 200);
        }
        serde_json::to_vec(&trimmed).unwrap_or_else(|_| br#"{"type":"inbox"}"#.to_vec())
    }
}

fn truncate_bytes(text: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if out.len() + ch.len_utf8() > max_bytes {
            break;
        }
        out.push(ch);
    }
    out
}

/// One push request to deliver: encrypted plaintext, RFC 8030 headers, and backoff policy.
pub(super) struct PushDelivery {
    pub(super) plaintext: Vec<u8>,
    pub(super) topic: String,
    pub(super) ttl: &'static str,
    pub(super) urgency: &'static str,
    pub(super) is_new_notice: bool,
    pub(super) force: bool,
}

impl PushDelivery {
    pub(super) fn for_notice(entry: &app_notification::Model) -> Self {
        let payload = DirectPayload::notice(entry);
        let ttl = if entry.kind == "test" {
            TTL_EPHEMERAL_SECONDS
        } else {
            TTL_NOTICE_SECONDS
        };
        Self {
            plaintext: payload.encode(),
            topic: topic(&entry.tag),
            ttl,
            urgency: "high",
            is_new_notice: true,
            force: entry.kind == "test",
        }
    }

    pub(super) fn for_dismiss(subject: &str) -> Self {
        let payload = DirectPayload::dismiss(subject);
        Self {
            plaintext: payload.encode(),
            topic: topic(subject),
            ttl: TTL_EPHEMERAL_SECONDS,
            urgency: "high",
            is_new_notice: true,
            force: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct BackoffEntry {
    attempts: usize,
    last_attempt_at: Instant,
    next_at: Instant,
}

/// Per-device transient push backoff; a fresh notice bypasses stale backoff after a short gap.
#[derive(Default)]
pub(super) struct BackoffTracker {
    entries: Mutex<HashMap<Uuid, BackoffEntry>>,
}

impl BackoffTracker {
    pub(super) fn should_skip(
        &self,
        device_id: Uuid,
        now: Instant,
        is_new_notice: bool,
        force: bool,
    ) -> bool {
        if force {
            return false;
        }
        let guard = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(entry) = guard.get(&device_id) else {
            return false;
        };
        if now >= entry.next_at {
            return false;
        }
        if is_new_notice
            && now.saturating_duration_since(entry.last_attempt_at) >= NEW_NOTICE_BYPASS_MIN_GAP
        {
            return false;
        }
        true
    }

    pub(super) fn record_success(&self, device_id: Uuid) {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&device_id);
    }

    pub(super) fn record_failure(
        &self,
        device_id: Uuid,
        now: Instant,
        retry_after_secs: Option<u64>,
    ) {
        let mut guard = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let attempts = guard.get(&device_id).map_or(0, |e| e.attempts) + 1;
        let wait_secs = retry_after_secs
            .map(|secs| secs.clamp(5, 900))
            .unwrap_or_else(|| {
                BACKOFF_STEPS_SECS[(attempts - 1).min(BACKOFF_STEPS_SECS.len() - 1)]
            });
        guard.insert(
            device_id,
            BackoffEntry {
                attempts,
                last_attempt_at: now,
                next_at: now + Duration::from_secs(wait_secs),
            },
        );
    }
}

/// Outcomes of push requests since the server started.
#[derive(Default)]
pub(super) struct Stats {
    sent: AtomicU64,
    gone: AtomicU64,
    failed: AtomicU64,
}

impl Stats {
    fn record(&self, outcome: &Outcome) {
        let counter = match outcome {
            Outcome::Sent => &self.sent,
            Outcome::Gone(_) => &self.gone,
            Outcome::RejectedPayload(_) | Outcome::Failed { .. } => &self.failed,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }

    fn snapshot(&self) -> [(&'static str, u64); 3] {
        [
            ("sent", self.sent.load(Ordering::Relaxed)),
            ("gone", self.gone.load(Ordering::Relaxed)),
            ("failed", self.failed.load(Ordering::Relaxed)),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Outcome {
    /// Accepted by the push server (2xx).
    Sent,
    /// The push server reports the subscription as gone (404/410) or VAPID-mismatched (401/403).
    Gone(&'static str),
    /// The push server rejected this single payload (400/413): keep the valid subscription.
    RejectedPayload(u16),
    /// Transient push service / transport failure (429/5xx/network).
    Failed {
        code: String,
        retry_after_secs: Option<u64>,
    },
}

fn b64url(bytes: &[u8]) -> String {
    openssl::base64::encode_block(bytes)
        .replace('+', "-")
        .replace('/', "_")
        .trim_end_matches('=')
        .to_owned()
}

fn b64url_decode(text: &str) -> Result<Vec<u8>> {
    let invalid = || Error::Invalid("push keys must be base64url");
    if text.is_empty()
        || !text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(invalid());
    }
    let mut standard = text.replace('-', "+").replace('_', "/");
    while !standard.len().is_multiple_of(4) {
        standard.push('=');
    }
    openssl::base64::decode_block(&standard).map_err(|_| invalid())
}

fn group() -> Result<EcGroup> {
    EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).map_err(|_| Error::Internal)
}

/// The server's VAPID key, derived from the Cookie key so it survives restarts.
fn vapid_key(key: &CookieKey) -> Result<EcKey<Private>> {
    let group = group()?;
    let mut ctx = BigNumContext::new().map_err(|_| Error::Internal)?;
    let mut order = BigNum::new().map_err(|_| Error::Internal)?;
    group
        .order(&mut order, &mut ctx)
        .map_err(|_| Error::Internal)?;
    // d = seed mod (n - 1) + 1 lies in [1, n - 1].
    let seed = BigNum::from_slice(&key.derive(VAPID_PURPOSE)?).map_err(|_| Error::Internal)?;
    let mut range = BigNum::new().map_err(|_| Error::Internal)?;
    range
        .checked_sub(
            &order,
            BigNum::from_u32(1).map_err(|_| Error::Internal)?.as_ref(),
        )
        .map_err(|_| Error::Internal)?;
    let mut d = BigNum::new().map_err(|_| Error::Internal)?;
    d.nnmod(&seed, &range, &mut ctx)
        .map_err(|_| Error::Internal)?;
    d.add_word(1).map_err(|_| Error::Internal)?;
    private_key(&group, d)
}

fn private_key(group: &EcGroup, d: BigNum) -> Result<EcKey<Private>> {
    let mut ctx = BigNumContext::new().map_err(|_| Error::Internal)?;
    let mut public = EcPoint::new(group).map_err(|_| Error::Internal)?;
    public
        .mul_generator2(group, &d, &mut ctx)
        .map_err(|_| Error::Internal)?;
    EcKey::from_private_components(group, &d, &public).map_err(|_| Error::Internal)
}

fn uncompressed(key: &EcKey<impl openssl::pkey::HasPublic>) -> Result<Vec<u8>> {
    let mut ctx = BigNumContext::new().map_err(|_| Error::Internal)?;
    key.public_key()
        .to_bytes(key.group(), PointConversionForm::UNCOMPRESSED, &mut ctx)
        .map_err(|_| Error::Internal)
}

/// The VAPID public key the app registers with its distributor (base64url, uncompressed P-256).
fn public_key(key: &CookieKey) -> Result<String> {
    Ok(b64url(&uncompressed(&vapid_key(key)?)?))
}

fn hmac(key: &[u8], data: &[&[u8]]) -> Result<Vec<u8>> {
    let key = PKey::hmac(key).map_err(|_| Error::Internal)?;
    let mut signer = Signer::new(MessageDigest::sha256(), &key).map_err(|_| Error::Internal)?;
    for part in data {
        signer.update(part).map_err(|_| Error::Internal)?;
    }
    signer.sign_to_vec().map_err(|_| Error::Internal)
}

/// HKDF-SHA256 for outputs of at most one hash length.
fn hkdf(salt: &[u8], ikm: &[u8], info: &[u8], len: usize) -> Result<Vec<u8>> {
    let prk = hmac(salt, &[ikm])?;
    let mut okm = hmac(&prk, &[info, &[1]])?;
    okm.truncate(len);
    Ok(okm)
}

fn receiver_point(group: &EcGroup, receiver: &[u8]) -> Result<EcPoint> {
    let mut ctx = BigNumContext::new().map_err(|_| Error::Internal)?;
    if receiver.len() != 65 || receiver[0] != 4 {
        return Err(Error::Invalid("invalid push subscription keys"));
    }
    EcPoint::from_bytes(group, receiver, &mut ctx)
        .map_err(|_| Error::Invalid("invalid push subscription keys"))
}

/// RFC 8291 aes128gcm body for one record, from an explicit sender key and salt.
fn encrypt_with(
    plaintext: &[u8],
    receiver: &[u8],
    auth: &[u8],
    sender: &EcKey<Private>,
    salt: &[u8; 16],
) -> Result<Vec<u8>> {
    let group = group()?;
    let point = receiver_point(&group, receiver)?;
    let peer = PKey::from_ec_key(
        EcKey::from_public_key(&group, &point)
            .map_err(|_| Error::Invalid("invalid push subscription keys"))?,
    )
    .map_err(|_| Error::Internal)?;
    let own = PKey::from_ec_key(sender.clone()).map_err(|_| Error::Internal)?;
    let mut deriver = Deriver::new(&own).map_err(|_| Error::Internal)?;
    deriver.set_peer(&peer).map_err(|_| Error::Internal)?;
    let shared = deriver.derive_to_vec().map_err(|_| Error::Internal)?;
    let sender_public = uncompressed(sender)?;
    let mut key_info = b"WebPush: info\0".to_vec();
    key_info.extend_from_slice(receiver);
    key_info.extend_from_slice(&sender_public);
    let ikm = hkdf(auth, &shared, &key_info, 32)?;
    let cek = hkdf(salt, &ikm, b"Content-Encoding: aes128gcm\0", 16)?;
    let nonce = hkdf(salt, &ikm, b"Content-Encoding: nonce\0", 12)?;
    let mut padded = plaintext.to_vec();
    padded.push(2); // last-record delimiter
    let mut tag = [0; 16];
    let ciphertext = encrypt_aead(
        Cipher::aes_128_gcm(),
        &cek,
        Some(&nonce),
        &[],
        &padded,
        &mut tag,
    )
    .map_err(|_| Error::Internal)?;
    let mut body = Vec::with_capacity(86 + ciphertext.len() + 16);
    body.extend_from_slice(salt);
    body.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    body.push(sender_public.len() as u8);
    body.extend_from_slice(&sender_public);
    body.extend_from_slice(&ciphertext);
    body.extend_from_slice(&tag);
    Ok(body)
}

/// Encrypts with a fresh sender key and salt for every message.
fn encrypt(plaintext: &[u8], receiver: &[u8], auth: &[u8]) -> Result<Vec<u8>> {
    let group = group()?;
    let sender = EcKey::generate(&group).map_err(|_| Error::Internal)?;
    let mut salt = [0; 16];
    rand::rngs::OsRng
        .try_fill_bytes(&mut salt)
        .map_err(|_| Error::Random)?;
    encrypt_with(plaintext, receiver, auth, &sender, &salt)
}

/// RFC 8292 VAPID authorization for one push service origin; `subject` is a contact URI.
fn vapid_header(key: &CookieKey, endpoint: &str, subject: Option<&str>) -> Result<String> {
    let url = Url::parse(endpoint).map_err(|_| Error::Internal)?;
    let mut claims = json!({
        "aud": url.origin().ascii_serialization(),
        "exp": Utc::now().timestamp() + 12 * 3600,
    });
    if let Some(subject) = subject {
        claims["sub"] = json!(subject);
    }
    let header = b64url(br#"{"typ":"JWT","alg":"ES256"}"#);
    let signing_input = format!("{header}.{}", b64url(claims.to_string().as_bytes()));
    let vapid = vapid_key(key)?;
    let digest =
        hash(MessageDigest::sha256(), signing_input.as_bytes()).map_err(|_| Error::Internal)?;
    let signature = EcdsaSig::sign(&digest, &vapid).map_err(|_| Error::Internal)?;
    let mut raw = signature
        .r()
        .to_vec_padded(32)
        .map_err(|_| Error::Internal)?;
    raw.extend(
        signature
            .s()
            .to_vec_padded(32)
            .map_err(|_| Error::Internal)?,
    );
    Ok(format!(
        "vapid t={signing_input}.{}, k={}",
        b64url(&raw),
        b64url(&uncompressed(&vapid)?)
    ))
}

/// What the app sends after its distributor gave it an endpoint; `p256dh` and `auth`
/// are the app's own Web Push keys (base64url), so only the app can read a push.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::dashboard) struct PushInput {
    endpoint: String,
    p256dh: String,
    auth: String,
}

impl PushInput {
    /// The subscription to store: a public HTTPS endpoint and well-formed P-256 keys.
    fn validated(self) -> Result<Self> {
        let endpoint = validate_public_https_url(
            &self.endpoint,
            MAX_ENDPOINT,
            "push endpoint must be an HTTPS URL on a public host name",
        )?;
        receiver_point(&group()?, &b64url_decode(&self.p256dh)?)?;
        if b64url_decode(&self.auth)?.len() != 16 {
            return Err(Error::Invalid("invalid push subscription keys"));
        }
        Ok(Self { endpoint, ..self })
    }
}

#[derive(Serialize)]
pub(in crate::dashboard) struct PushView {
    /// The application server key to register with the distributor (base64url).
    vapid_public_key: String,
    /// Whether the server holds a push subscription for this installation.
    registered: bool,
    /// Last time a push service returned 2xx for this installation.
    push_ok_at: Option<DateTime<Utc>>,
    /// Sanitized error code from the last failed push, if any.
    push_error: Option<String>,
}

#[derive(Serialize)]
pub(in crate::dashboard) struct TestPushView {
    /// True iff the push service accepted the live test push (HTTP 2xx) right now.
    pub(in crate::dashboard) delivered_to_fcm: bool,
    /// "ok" | "failing" | "gone" | "none".
    pub(in crate::dashboard) push_state: &'static str,
    /// Sanitized reason when not delivered (never an endpoint or upstream retcode).
    pub(in crate::dashboard) error: Option<String>,
}

fn client() -> Option<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .timeout(Duration::from_secs(10))
                .redirect(reqwest::redirect::Policy::none())
                .user_agent("AHD notifications")
                .build()
                .ok()
        })
        .as_ref()
}

/// One push request to one subscription. Errors never include the endpoint.
async fn send_one(
    key: &CookieKey,
    subject: Option<&str>,
    subscription: &PushInput,
    delivery: &PushDelivery,
) -> Outcome {
    let (Ok(receiver), Ok(auth)) = (
        b64url_decode(&subscription.p256dh),
        b64url_decode(&subscription.auth),
    ) else {
        return Outcome::Gone("invalid_keys");
    };
    let body = match encrypt(&delivery.plaintext, &receiver, &auth) {
        Ok(body) => body,
        Err(Error::Invalid(_)) => return Outcome::Gone("invalid_keys"),
        Err(_) => {
            return Outcome::Failed {
                code: "encrypt_error".to_owned(),
                retry_after_secs: None,
            };
        }
    };
    let (Ok(authorization), Some(client)) =
        (vapid_header(key, &subscription.endpoint, subject), client())
    else {
        return Outcome::Failed {
            code: "client_error".to_owned(),
            retry_after_secs: None,
        };
    };
    let response = client
        .post(&subscription.endpoint)
        .header("TTL", delivery.ttl)
        .header("Urgency", delivery.urgency)
        .header("Topic", &delivery.topic)
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("Authorization", authorization)
        .body(body)
        .send()
        .await;
    match response {
        Ok(response) => {
            let status = response.status().as_u16();
            let retry_after_secs = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok());
            match status {
                200..=299 => Outcome::Sent,
                404 => Outcome::Gone("http_404"),
                410 => Outcome::Gone("http_410"),
                401 => Outcome::Gone("http_401"),
                403 => Outcome::Gone("http_403"),
                400 | 413 => Outcome::RejectedPayload(status),
                other => Outcome::Failed {
                    code: format!("http_{other}"),
                    retry_after_secs,
                },
            }
        }
        Err(_) => Outcome::Failed {
            code: "transport".to_owned(),
            retry_after_secs: None,
        },
    }
}

/// Drops every push subscription and device-scoped bearer token of a user: account disable,
/// password reset, and deletion, next to session and API token revocation, in the caller's transaction.
pub(in crate::dashboard) async fn revoke_all(db: &impl ConnectionTrait, user: Uuid) -> Result<()> {
    app_device::Entity::update_many()
        .col_expr(
            app_device::Column::PushSubscription,
            Expr::value(Option::<Vec<u8>>::None),
        )
        .col_expr(
            app_device::Column::TokenHash,
            Expr::value(Option::<Vec<u8>>::None),
        )
        .col_expr(
            app_device::Column::PushError,
            Expr::value(Option::<String>::None),
        )
        .filter(app_device::Column::UserId.eq(user))
        .exec(db)
        .await?;
    Ok(())
}

impl Notifications {
    fn push_key(&self) -> Result<&Arc<CookieKey>> {
        self.key
            .as_ref()
            .ok_or(Error::Unavailable("push is not configured"))
    }

    /// Re-authenticates a session or device token for a device-scoped route, enforcing that
    /// a `DeviceToken` may only act on its own `device` id (`403` otherwise) and rejecting API tokens.
    pub(super) async fn own_device_scoped(
        &self,
        actor: &Identity,
        device: Uuid,
    ) -> Result<app_device::Model> {
        let fresh = match actor.credential {
            Credential::ApiToken { .. } => return Err(Error::Forbidden),
            Credential::DeviceToken { device_id } if device_id != device => {
                return Err(Error::Forbidden);
            }
            Credential::Session { .. } | Credential::DeviceToken { .. } => {
                reauthenticate(&self.db, actor).await?
            }
        };
        require_ready(&fresh.user)?;
        app_device::Entity::find_by_id(device)
            .filter(app_device::Column::UserId.eq(fresh.user.id))
            .one(&self.db)
            .await?
            .ok_or(Error::NotFound)
    }

    async fn store_push(&self, device: &app_device::Model, sealed: Option<Vec<u8>>) -> Result<()> {
        app_device::Entity::update_many()
            .col_expr(app_device::Column::PushSubscription, Expr::value(sealed))
            .col_expr(
                app_device::Column::PushError,
                Expr::value(Option::<String>::None),
            )
            .col_expr(app_device::Column::LastSeenAt, Expr::value(Utc::now()))
            .filter(app_device::Column::Id.eq(device.id))
            .filter(app_device::Column::UserId.eq(device.user_id))
            .exec(&self.db)
            .await?;
        self.push_backoff.record_success(device.id);
        Ok(())
    }

    async fn record_push_ok(&self, device_id: Uuid) -> Result<()> {
        app_device::Entity::update_many()
            .col_expr(app_device::Column::PushOkAt, Expr::value(Some(Utc::now())))
            .col_expr(
                app_device::Column::PushError,
                Expr::value(Option::<String>::None),
            )
            .filter(app_device::Column::Id.eq(device_id))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    async fn record_push_error(&self, device_id: Uuid, code: &str) -> Result<()> {
        app_device::Entity::update_many()
            .col_expr(
                app_device::Column::PushError,
                Expr::value(Some(code.to_owned())),
            )
            .filter(app_device::Column::Id.eq(device_id))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Clears a subscription the push server reported as gone, unless the app replaced it
    /// while the request was in flight.
    async fn drop_gone_push(&self, device: &app_device::Model, reason: &str) -> Result<()> {
        let Some(sent) = device.push_subscription.clone() else {
            return Ok(());
        };
        app_device::Entity::update_many()
            .col_expr(
                app_device::Column::PushSubscription,
                Expr::value(Option::<Vec<u8>>::None),
            )
            .col_expr(
                app_device::Column::PushError,
                Expr::value(Some(reason.to_owned())),
            )
            .filter(app_device::Column::Id.eq(device.id))
            .filter(app_device::Column::PushSubscription.eq(sent))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    async fn apply_outcome(&self, device: &app_device::Model, outcome: &Outcome) {
        self.push_stats.record(outcome);
        match outcome {
            Outcome::Sent => {
                self.push_backoff.record_success(device.id);
                if self.record_push_ok(device.id).await.is_err() {
                    tracing::warn!("app push ok timestamp update failed");
                }
            }
            Outcome::Gone(reason) => {
                self.push_backoff.record_success(device.id);
                if self.drop_gone_push(device, reason).await.is_err() {
                    tracing::warn!("app push cleanup failed");
                }
            }
            Outcome::RejectedPayload(status) => {
                let code = format!("http_{status}");
                tracing::warn!(status, "app push payload rejected; keeping subscription");
                if self.record_push_error(device.id, &code).await.is_err() {
                    tracing::warn!("app push error update failed");
                }
            }
            Outcome::Failed {
                code,
                retry_after_secs,
            } => {
                self.push_backoff
                    .record_failure(device.id, Instant::now(), *retry_after_secs);
                tracing::warn!(error = code.as_str(), "app push delivery failed");
                if self.record_push_error(device.id, code).await.is_err() {
                    tracing::warn!("app push error update failed");
                }
            }
        }
    }

    pub(in crate::dashboard) async fn app_push_view(
        &self,
        actor: &Identity,
        device: Uuid,
    ) -> Result<PushView> {
        let key = self.push_key()?;
        let device = self.own_device_scoped(actor, device).await?;
        Ok(PushView {
            vapid_public_key: public_key(key)?,
            registered: device.push_subscription.is_some(),
            push_ok_at: device.push_ok_at,
            push_error: device.push_error,
        })
    }

    /// Stores (replaces) the installation's push subscription.
    pub(in crate::dashboard) async fn set_app_push(
        &self,
        actor: &Identity,
        device: Uuid,
        input: PushInput,
    ) -> Result<()> {
        let key = self.push_key()?;
        let device = self.own_device_scoped(actor, device).await?;
        let input = input.validated()?;
        let text = serde_json::to_string(&input).map_err(|_| Error::Internal)?;
        let sealed = secret::seal(key, Purpose::AppPush, device.id, &text)?;
        self.store_push(&device, Some(sealed)).await
    }

    pub(in crate::dashboard) async fn remove_app_push(
        &self,
        actor: &Identity,
        device: Uuid,
    ) -> Result<()> {
        let device = self.own_device_scoped(actor, device).await?;
        self.store_push(&device, None).await
    }

    /// Synchronous end-to-end live test push for one installation (session-only).
    pub(in crate::dashboard) async fn test_app_device(
        &self,
        actor: &Identity,
        device_id: Uuid,
    ) -> Result<TestPushView> {
        let fresh = self.app_ready(actor).await?;
        let device = app_device::Entity::find_by_id(device_id)
            .filter(app_device::Column::UserId.eq(fresh.user.id))
            .one(&self.db)
            .await?
            .ok_or(Error::NotFound)?;
        let (channel, _) = self.personal_channel(fresh.user.id).await?;
        let notice = super::Notice::new("test", format!("test:{}", device.id));
        let entry = self
            .insert_app_notification(fresh.user.id, &notice, &channel.language)
            .await?;
        let Some(key) = self.key.clone() else {
            return Ok(TestPushView {
                delivered_to_fcm: false,
                push_state: "none",
                error: Some("unconfigured".to_owned()),
            });
        };
        let Some(blob) = device.push_subscription.as_deref() else {
            return Ok(TestPushView {
                delivered_to_fcm: false,
                push_state: "none",
                error: Some("no_subscription".to_owned()),
            });
        };
        let delivery = PushDelivery::for_notice(&entry);
        let subscription = secret::open(&key, Purpose::AppPush, device.id, blob)
            .ok()
            .and_then(|text| serde_json::from_str::<PushInput>(&text).ok());
        let subject = self
            .origin
            .starts_with("https://")
            .then(|| self.origin.clone());
        let outcome = match &subscription {
            Some(subscription) => send_one(&key, subject.as_deref(), subscription, &delivery).await,
            None => Outcome::Gone("unreadable_subscription"),
        };
        self.apply_outcome(&device, &outcome).await;
        Ok(match outcome {
            Outcome::Sent => TestPushView {
                delivered_to_fcm: true,
                push_state: "ok",
                error: None,
            },
            Outcome::Gone(code) => TestPushView {
                delivered_to_fcm: false,
                push_state: "gone",
                error: Some(code.to_owned()),
            },
            Outcome::RejectedPayload(status) => TestPushView {
                delivered_to_fcm: false,
                push_state: "failing",
                error: Some(format!("http_{status}")),
            },
            Outcome::Failed { code, .. } => TestPushView {
                delivered_to_fcm: false,
                push_state: "failing",
                error: Some(code),
            },
        })
    }

    /// Sends one direct encrypted notice to every subscribed installation of `user`.
    pub(super) async fn push_notice_to_app(&self, user: Uuid, entry: &app_notification::Model) {
        let delivery = Arc::new(PushDelivery::for_notice(entry));
        self.push_delivery_to_app(user, delivery).await;
    }

    /// Sends a silent `dismiss: true` WebPush to remove a resolved notice from Android shades.
    pub(super) async fn dismiss_on_app(&self, user: Uuid, subject: &str) {
        let delivery = Arc::new(PushDelivery::for_dismiss(subject));
        self.push_delivery_to_app(user, delivery).await;
    }

    async fn push_delivery_to_app(&self, user: Uuid, delivery: Arc<PushDelivery>) {
        let Some(key) = self.key.clone() else {
            return;
        };
        let devices = match app_device::Entity::find()
            .filter(app_device::Column::UserId.eq(user))
            .filter(app_device::Column::PushSubscription.is_not_null())
            .all(&self.db)
            .await
        {
            Ok(devices) => devices,
            Err(_) => {
                tracing::warn!("app push lookup failed");
                return;
            }
        };
        let subject = self
            .origin
            .starts_with("https://")
            .then(|| self.origin.clone());
        let now = Instant::now();
        let mut sends = tokio::task::JoinSet::new();
        for device in devices {
            if self
                .push_backoff
                .should_skip(device.id, now, delivery.is_new_notice, delivery.force)
            {
                continue;
            }
            let subscription = device
                .push_subscription
                .as_deref()
                .and_then(|blob| secret::open(&key, Purpose::AppPush, device.id, blob).ok())
                .and_then(|text| serde_json::from_str::<PushInput>(&text).ok());
            let (key, subject, delivery) =
                (Arc::clone(&key), subject.clone(), Arc::clone(&delivery));
            sends.spawn(async move {
                let outcome = match &subscription {
                    Some(subscription) => {
                        send_one(&key, subject.as_deref(), subscription, &delivery).await
                    }
                    // Unreadable after a key change: the app registers again on its next start.
                    None => Outcome::Gone("unreadable_subscription"),
                };
                (device, outcome)
            });
        }
        while let Some(joined) = sends.join_next().await {
            let Ok((device, outcome)) = joined else {
                continue;
            };
            self.apply_outcome(&device, &outcome).await;
        }
    }

    /// Push request outcomes since start (`sent`, `gone`, `failed`).
    pub(in crate::dashboard) fn push_outcomes(&self) -> [(&'static str, u64); 3] {
        self.push_stats.snapshot()
    }
}

#[cfg(test)]
#[path = "push_tests.rs"]
mod tests;
