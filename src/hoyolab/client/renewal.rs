//! Minting a fresh `ltoken_v2` and `cookie_token_v2` from an `stoken` (v2) on HoYoverse's
//! passport service, as genshin.py's `fetch_cookie_with_stoken_v2` and hoyolab-auto's
//! `updateCookie` send it (sources in `docs/hoyolab/stoken.md`). One call is one request;
//! it is never retried here. Only the numeric retcode of an error answer is kept: the
//! message, the request Cookie and the minted tokens never appear in an error.
use super::{Error, Result, read_body, shared_http};
use rand::distr::{Alphabetic, SampleString};
use reqwest::{
    Client, Method,
    header::{CONTENT_TYPE, COOKIE, HeaderValue},
};
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};

/// genshin.py `COOKIE_V2_REFRESH_URL`.
pub const RENEWAL_URL: &str =
    "https://sg-public-api.hoyoverse.com/account/ma-passport/token/getBySToken";
/// genshin.py and hoyolab-auto send this `x-rpc-app_id` (the HoYoLAB app).
const APP_ID: &str = "c9oqaq3s3gu8";
/// genshin.py `DS_SALT["app_login"]` (hoyolab-auto `APP_LOGIN_SALT`).
const APP_LOGIN_SALT: &str = "IZPgfb0dRPtBeLuFkdDznSZ6f4wWt6y2";
/// `token_type` 2 is `ltoken_v2`, 4 is `cookie_token_v2` (genshin.py).
const LTOKEN: i64 = 2;
const COOKIE_TOKEN: i64 = 4;
/// Both are asked for, as hoyolab-auto does (genshin.py asks only for 4 on redemption).
const BODY: &str = r#"{"dst_token_types":[2,4]}"#;

/// The retcodes genshin.py's `errors.py` reads as invalid credentials (`InvalidCookies`):
/// for this endpoint they mean the `stoken` itself was refused. No source documents the
/// passport service's own codes, so every other answer is only a failed renewal.
pub const STOKEN_REJECTED_RETCODES: [i64; 3] = [-100, 10001, -1071];

/// Whether `error` is an answer that refused the `stoken` (see `STOKEN_REJECTED_RETCODES`).
pub fn stoken_rejected(error: &Error) -> bool {
    matches!(error, Error::Upstream { code } if STOKEN_REJECTED_RETCODES.contains(code))
}

/// What the renewal needs: the `stoken` (v2), the account's MID and its HoYoLAB account ID.
#[derive(Clone, Copy)]
pub struct RenewalCredentials<'a> {
    pub stoken: &'a str,
    pub mid: &'a str,
    pub account_id: &'a str,
}

/// The two minted tokens. Debug output never shows them.
#[derive(Clone, PartialEq, Eq)]
pub struct RenewedTokens {
    pub ltoken_v2: String,
    pub cookie_token_v2: String,
}

impl std::fmt::Debug for RenewedTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RenewedTokens { .. }")
    }
}

/// A client holding only the renewal Cookie; the Cookie is never included in errors.
pub struct TokenRenewalClient {
    http: Client,
    cookie: HeaderValue,
}

impl TokenRenewalClient {
    pub fn new(credentials: RenewalCredentials<'_>) -> Result<Self> {
        Self::with_http(shared_http()?, credentials)
    }

    pub(super) fn with_http(http: Client, credentials: RenewalCredentials<'_>) -> Result<Self> {
        let mut cookie = HeaderValue::from_str(&renewal_cookie(credentials)?)
            .map_err(|_| "更新用のCookieが不正です")?;
        cookie.set_sensitive(true);
        Ok(Self { http, cookie })
    }

    /// Sends the one renewal request.
    pub async fn renew(&self) -> Result<RenewedTokens> {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Error::Clock)?
            .as_secs();
        let nonce = Alphabetic.sample_string(&mut rand::rng(), 6);
        decode(&read_body(self.prepare(&app_login_ds(timestamp, &nonce))).await?)
    }

    /// A POST with the JSON body, the app-login DS, the app ID and the Cookie.
    fn prepare(&self, ds: &str) -> reqwest::RequestBuilder {
        self.http
            .request(Method::POST, RENEWAL_URL)
            .header("ds", ds)
            .header("x-rpc-app_id", APP_ID)
            .header(CONTENT_TYPE, "application/json")
            .header(COOKIE, self.cookie.clone())
            .body(BODY)
    }
}

/// genshin.py sends its whole login Cookie set plus `mid` (the endpoint's name for
/// `ltmid_v2`); hoyolab-auto only `stoken` and `mid`. AHD sends genshin.py's set without
/// any other token: `stoken`, `mid` and the account's ID and MID under their v2 names.
fn renewal_cookie(credentials: RenewalCredentials<'_>) -> Result<String> {
    let RenewalCredentials {
        stoken,
        mid,
        account_id,
    } = credentials;
    let token_ok = |value: &str| {
        !value.is_empty()
            && value
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b';' | b'"' | b',' | b'\\'))
    };
    let account_ok = !account_id.is_empty() && account_id.bytes().all(|b| b.is_ascii_digit());
    if !token_ok(stoken) || !token_ok(mid) || !account_ok {
        return Err("更新用のstokenまたはmidが不正です".into());
    }
    Ok(format!(
        "stoken={stoken}; mid={mid}; ltuid_v2={account_id}; ltmid_v2={mid}; \
         account_id_v2={account_id}; account_mid_v2={mid}"
    ))
}

/// genshin.py `generate_dynamic_secret(DS_SALT["app_login"])`: the overseas DS form with
/// the app-login salt.
fn app_login_ds(timestamp: u64, nonce: &str) -> String {
    super::sign_secret_with(APP_LOGIN_SALT, timestamp, nonce)
}

/// The envelope: retcode 0 with `data.tokens[]`, where both token types must be present.
/// Any other retcode is `Error::Upstream` with only that number.
fn decode(body: &[u8]) -> Result<RenewedTokens> {
    #[derive(Deserialize)]
    struct Envelope {
        #[serde(default)]
        data: Option<Data>,
    }
    #[derive(Deserialize)]
    struct Data {
        tokens: Vec<Token>,
    }
    #[derive(Deserialize)]
    struct Token {
        token_type: i64,
        token: String,
    }
    #[derive(Deserialize)]
    struct Head {
        retcode: i64,
    }
    let head: Head = serde_json::from_slice(body).map_err(|_| Error::InvalidEnvelope)?;
    if head.retcode != 0 {
        return Err(Error::Upstream { code: head.retcode });
    }
    // The token values are never echoed: a malformed `data` is reported without detail.
    let envelope: Envelope = serde_json::from_slice(body)
        .map_err(|_| Error::InvalidData("トークン更新の応答の形式が不正です".into()))?;
    let tokens = envelope.data.ok_or(Error::MissingData)?.tokens;
    let find = |kind: i64| {
        tokens
            .iter()
            .find(|token| token.token_type == kind && !token.token.is_empty())
            .map(|token| token.token.clone())
            .ok_or_else(|| {
                Error::InvalidData("トークン更新の応答に必要なトークンがありません".into())
            })
    };
    Ok(RenewedTokens {
        ltoken_v2: find(LTOKEN)?,
        cookie_token_v2: find(COOKIE_TOKEN)?,
    })
}

#[cfg(test)]
#[path = "renewal_tests.rs"]
mod tests;
