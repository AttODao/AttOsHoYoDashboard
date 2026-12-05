//! Shared stand-ins for token-renewal tests: links sealed with a synthetic `stoken` and a
//! gateway whose HoYoLAB rejects chosen tokens and whose HoYoverse mints numbered ones.
use super::{
    credentials::{CookieKey, Credentials},
    gateway::{DailyAward, DailyState, Gateway, SignState},
};
use crate::dashboard::db::entities::hoyolab_account;
use attoshoyodashboard::{
    challenge::Challenge,
    game::GameKind,
    hoyolab::{Error as UpstreamError, RecordAccount, RenewedTokens, Result as UpstreamResult},
    models::account::Account,
};
use chrono::Utc;
use sea_orm::{ActiveModelTrait, DatabaseConnection, Set};
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use uuid::Uuid;

/// The synthetic stale ltoken of `uid`'s link (the one HoYoLAB is made to reject).
pub(in crate::dashboard) fn stale_ltoken(uid: &str) -> String {
    format!("v2_stale-ltoken-{uid}")
}

/// A full synthetic Cookie of `uid` with redemption credentials and an `stoken`.
pub(in crate::dashboard) fn stoken_cookie(uid: &str) -> String {
    format!(
        "ltoken_v2={}; ltuid_v2={uid}; ltmid_v2=synthetic_mid; cookie_token_v2=stale-cookie-token-{uid}; account_id_v2={uid}; stoken=v2_synthetic-stoken-{uid}",
        stale_ltoken(uid)
    )
}

/// A link of `owner` for `uid` in `status`, sealed with `stoken_cookie(uid)`.
pub(in crate::dashboard) async fn stoken_link(
    db: &DatabaseConnection,
    key: &CookieKey,
    owner: Uuid,
    uid: &str,
    status: &str,
) -> hoyolab_account::Model {
    let cookie = Credentials::parse_submitted(&stoken_cookie(uid)).unwrap();
    hoyolab_account::ActiveModel {
        id: Set(Uuid::new_v4()),
        owner_user_id: Set(owner),
        hoyolab_uid: Set(Some(uid.to_owned())),
        encrypted_credentials: Set(Some(key.seal(owner, Some(uid), &cookie).unwrap())),
        credential_version: Set(1),
        auth_status: Set(status.to_owned()),
        created_at: Set(Utc::now()),
        updated_at: Set(Utc::now()),
        verified_at: Set(Some(Utc::now())),
        redemption_credentials: Set(true),
        renewal_credentials: Set(true),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
}

/// Scripted renewal answers (in call order; by default fresh tokens numbered by call) and
/// the identity the minted tokens report (by default the Cookie's own claim).
#[derive(Clone, Default)]
pub(in crate::dashboard) struct Renewals {
    answers: Arc<Mutex<VecDeque<UpstreamResult<RenewedTokens>>>>,
    calls: Arc<AtomicUsize>,
    identity: Arc<Mutex<Option<String>>>,
}

impl Renewals {
    pub(in crate::dashboard) fn push(&self, answer: UpstreamResult<RenewedTokens>) {
        self.answers.lock().unwrap().push_back(answer);
    }

    /// Minted tokens report `uid` as their account (another account's tokens).
    pub(in crate::dashboard) fn identity_as(&self, uid: &str) {
        *self.identity.lock().unwrap() = Some(uid.to_owned());
    }

    pub(in crate::dashboard) fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    pub(in crate::dashboard) fn renew(&self) -> UpstreamResult<RenewedTokens> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        self.answers.lock().unwrap().pop_front().unwrap_or_else(|| {
            Ok(RenewedTokens {
                ltoken_v2: format!("v2_fresh-ltoken-{call}"),
                cookie_token_v2: format!("fresh-cookie-token-{call}"),
            })
        })
    }

    pub(in crate::dashboard) fn identity(&self, cookie: &Credentials) -> (String, String) {
        let uid = self
            .identity
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| cookie.claimed_uid().to_owned());
        (uid.clone(), uid)
    }
}

/// HoYoLAB that rejects the tokens in `rejected` (-100) and answers everything else with
/// a small synthetic success; every request's ltoken header is recorded.
#[derive(Clone, Default)]
pub(in crate::dashboard) struct ScriptedGateway {
    pub(in crate::dashboard) renewals: Renewals,
    rejected: Arc<Mutex<HashSet<String>>>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl ScriptedGateway {
    /// HoYoLAB rejects `ltoken` from now on.
    pub(in crate::dashboard) fn reject(&self, ltoken: &str) {
        self.rejected.lock().unwrap().insert(ltoken.to_owned());
    }

    /// The ltoken of every request so far, in order (renewal requests excluded).
    pub(in crate::dashboard) fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    fn check(&self, cookie: &Credentials) -> UpstreamResult<()> {
        let token = cookie
            .as_str()
            .split("; ")
            .find_map(|part| part.strip_prefix("ltoken_v2="))
            .unwrap_or_default()
            .to_owned();
        self.requests.lock().unwrap().push(token.clone());
        if self.rejected.lock().unwrap().contains(&token) {
            return Err(UpstreamError::Upstream { code: -100 });
        }
        Ok(())
    }
}

impl Gateway for ScriptedGateway {
    async fn identity(&self, cookie: &Credentials) -> UpstreamResult<(String, String)> {
        self.check(cookie)?;
        Ok(self.renewals.identity(cookie))
    }
    async fn roles(&self, cookie: &Credentials) -> UpstreamResult<Vec<Account>> {
        self.check(cookie)?;
        Ok(Vec::new())
    }
    async fn note(
        &self,
        cookie: &Credentials,
        _: GameKind,
        _: &RecordAccount,
    ) -> UpstreamResult<Value> {
        self.check(cookie)?;
        Ok(json!({"current_resin": 10, "max_resin": 200}))
    }
    async fn challenge(
        &self,
        cookie: &Credentials,
        _: Challenge,
        _: &RecordAccount,
    ) -> UpstreamResult<Value> {
        self.check(cookie)?;
        Ok(json!({}))
    }
    async fn calendar(
        &self,
        cookie: &Credentials,
        _: GameKind,
        _: &RecordAccount,
    ) -> UpstreamResult<Value> {
        self.check(cookie)?;
        Ok(json!({}))
    }
    async fn daily(&self, cookie: &Credentials, _: GameKind) -> UpstreamResult<DailyState> {
        self.check(cookie)?;
        Ok(DailyState {
            is_sign: true,
            total_sign_day: 1,
        })
    }
    async fn sign(&self, _: &Credentials, _: GameKind) -> UpstreamResult<SignState> {
        panic!("no check-in POST is scripted here")
    }
    async fn awards(&self, cookie: &Credentials, _: GameKind) -> UpstreamResult<Vec<DailyAward>> {
        self.check(cookie)?;
        Ok(Vec::new())
    }
    async fn renew(&self, _: &Credentials) -> UpstreamResult<RenewedTokens> {
        self.renewals.renew()
    }
}
