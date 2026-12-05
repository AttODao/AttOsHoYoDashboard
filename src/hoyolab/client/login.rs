//! The HoYoverse app password login, as genshin.py sends it
//! (`genshin/client/components/auth/subclients/app.py`, sources in `docs/hoyolab/stoken.md`):
//! `appLoginByPassword` with the account and password RSA-encrypted to HoYoverse's public
//! key, the Geetest branch (`-3101`, `x-rpc-aigis`), the email branch (`-3239`,
//! `x-rpc-verify`), and the email code requests. One call is one request; nothing is retried
//! here. Errors keep only the numeric retcode: upstream messages, the encrypted credentials,
//! tickets and tokens never appear in an error or in `Debug` output.
use super::{Error, Result, read_response, shared_http};
use base64::{Engine, engine::general_purpose::STANDARD};
use openssl::rsa::{Padding, Rsa};
use rand::distr::{Alphanumeric, SampleString};
use reqwest::{
    Client, Method,
    header::{CONTENT_TYPE, HeaderMap, HeaderValue},
};
use serde::Deserialize;
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};
use zeroize::{Zeroize, Zeroizing};

/// genshin.py `APP_LOGIN_URL`.
pub const LOGIN_URL: &str =
    "https://sg-public-api.hoyoverse.com/account/ma-passport/api/appLoginByPassword";
/// genshin.py `SEND_VERIFICATION_CODE_URL`.
pub const SEND_EMAIL_URL: &str =
    "https://sg-public-api.hoyoverse.com/account/ma-verifier/api/createEmailCaptchaByActionTicket";
/// genshin.py `VERIFY_EMAIL_URL`.
pub const VERIFY_EMAIL_URL: &str =
    "https://sg-public-api.hoyoverse.com/account/ma-verifier/api/verifyActionTicketPartly";

/// genshin.py `auth.py::LOGIN_KEY_TYPE_1`, the production key of the overseas app login.
const LOGIN_KEY: &[u8] = b"-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA4PMS2JVMwBsOIrYWRluY
wEiFZL7Aphtm9z5Eu/anzJ09nB00uhW+ScrDWFECPwpQto/GlOJYCUwVM/raQpAj
/xvcjK5tNVzzK94mhk+j9RiQ+aWHaTXmOgurhxSp3YbwlRDvOgcq5yPiTz0+kSeK
ZJcGeJ95bvJ+hJ/UMP0Zx2qB5PElZmiKvfiNqVUk8A8oxLJdBB5eCpqWV6CUqDKQ
KSQP4sM0mZvQ1Sr4UcACVcYgYnCbTZMWhJTWkrNXqI8TMomekgny3y+d6NX/cFa6
6jozFIF4HCX5aW8bp8C8vq2tFvFbleQ/Q3CU56EWWKMrOcpmFtRmC18s9biZBVR/
8QIDAQAB
-----END PUBLIC KEY-----
";
/// genshin.py `APP_LOGIN_HEADERS` (and `x-rpc-app_id`/`x-rpc-client_type` of
/// `EMAIL_SEND_HEADERS`/`EMAIL_VERIFY_HEADERS`).
const APP_ID: &str = "c9oqaq3s3gu8";
const CLIENT_TYPE: &str = "2";
const APP_VERSION: &str = "4.8.0";
const SDK_VERSION: &str = "2.2.0";
/// genshin.py `DS_SALT["app_login"]`.
const APP_LOGIN_SALT: &str = "IZPgfb0dRPtBeLuFkdDznSZ6f4wWt6y2";
/// genshin.py `errors.py`: Geetest required, email verification required.
const CAPTCHA_REQUIRED: i64 = -3101;
const EMAIL_REQUIRED: i64 = -3239;
/// Longest value accepted from the browser's Geetest result or a header ticket.
const MAX_FIELD: usize = 2048;
/// PKCS#1 v1.5 with a 2048-bit key leaves 245 bytes of plaintext.
const MAX_PLAINTEXT: usize = 245;

/// The account and password, RSA-encrypted (PKCS#1 v1.5, as python-rsa's `rsa.encrypt`)
/// to HoYoverse's public key and base64-encoded: the form genshin.py sends (and accepts
/// pre-encrypted with `encrypted=True`). AHD cannot decrypt it, but HoYoverse accepts it as
/// the login, so it is held like a secret: never shown, overwritten when dropped.
pub struct EncryptedLogin {
    account: String,
    password: String,
}

impl EncryptedLogin {
    /// Encrypts both values; the caller drops (and zeroizes) the plaintext.
    pub fn encrypt(account: &str, password: &str) -> Result<Self> {
        Self::encrypt_with(LOGIN_KEY, account, password)
    }

    fn encrypt_with(key: &[u8], account: &str, password: &str) -> Result<Self> {
        let key = Rsa::public_key_from_pem(key).map_err(|_| Error::ClientConfiguration)?;
        let encrypt = |text: &str| -> Result<String> {
            if text.is_empty() || text.len() > MAX_PLAINTEXT {
                return Err("ログイン情報の長さが不正です".into());
            }
            let mut out = Zeroizing::new(vec![0; key.size() as usize]);
            let len = key
                .public_encrypt(text.as_bytes(), &mut out, Padding::PKCS1)
                .map_err(|_| Error::ClientConfiguration)?;
            Ok(STANDARD.encode(&out[..len]))
        };
        Ok(Self {
            account: encrypt(account)?,
            password: encrypt(password)?,
        })
    }

    /// genshin.py posts `json=payload` (Python's `json.dumps`, with spaces) but signs the
    /// compact form; base64 needs no JSON escaping.
    fn bodies(&self) -> (Zeroizing<String>, Zeroizing<String>) {
        (
            Zeroizing::new(format!(
                r#"{{"account": "{}", "password": "{}"}}"#,
                self.account, self.password
            )),
            Zeroizing::new(format!(
                r#"{{"account":"{}","password":"{}"}}"#,
                self.account, self.password
            )),
        )
    }
}

impl Drop for EncryptedLogin {
    fn drop(&mut self) {
        self.account.zeroize();
        self.password.zeroize();
    }
}

impl std::fmt::Debug for EncryptedLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EncryptedLogin { .. }")
    }
}

/// A Geetest challenge from the `x-rpc-aigis` response header (genshin.py `SessionMMT` /
/// `SessionMMTv4`). The browser solves it with Geetest's own widget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Captcha {
    V3 {
        session_id: String,
        gt: String,
        challenge: String,
        new_captcha: i64,
        success: i64,
    },
    V4 {
        session_id: String,
        captcha_id: String,
        risk_type: String,
        new_captcha: i64,
        success: i64,
    },
}

impl Captcha {
    pub fn session_id(&self) -> &str {
        match self {
            Self::V3 { session_id, .. } | Self::V4 { session_id, .. } => session_id,
        }
    }
}

/// What the Geetest widget returned (`captcha.getValidate()`), for the challenge's session
/// (genshin.py `SessionMMTResult` / `SessionMMTv4Result`).
#[derive(Clone, PartialEq, Eq)]
pub enum CaptchaResult {
    V3 {
        session_id: String,
        geetest_challenge: String,
        geetest_validate: String,
        geetest_seccode: String,
    },
    V4 {
        session_id: String,
        captcha_id: String,
        lot_number: String,
        pass_token: String,
        gen_time: String,
        captcha_output: String,
    },
}

impl std::fmt::Debug for CaptchaResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CaptchaResult { .. }")
    }
}

impl CaptchaResult {
    /// genshin.py `get_aigis_header`: `{session_id};{base64(json.dumps(result))}`, the
    /// result without the session id, in the model's field order and Python's spacing.
    fn aigis_header(&self) -> Result<HeaderValue> {
        let (session_id, data) = match self {
            Self::V3 {
                session_id,
                geetest_challenge,
                geetest_validate,
                geetest_seccode,
            } => (
                session_id,
                python_object(&[
                    ("geetest_challenge", Json::Str(geetest_challenge)),
                    ("geetest_validate", Json::Str(geetest_validate)),
                    ("geetest_seccode", Json::Str(geetest_seccode)),
                ])?,
            ),
            Self::V4 {
                session_id,
                captcha_id,
                lot_number,
                pass_token,
                gen_time,
                captcha_output,
            } => (
                session_id,
                python_object(&[
                    ("captcha_id", Json::Str(captcha_id)),
                    ("lot_number", Json::Str(lot_number)),
                    ("pass_token", Json::Str(pass_token)),
                    ("gen_time", Json::Str(gen_time)),
                    ("captcha_output", Json::Str(captcha_output)),
                ])?,
            ),
        };
        if !header_safe(session_id) {
            return Err("CAPTCHAの結果が不正です".into());
        }
        sensitive(&format!("{session_id};{}", STANDARD.encode(data)))
    }
}

/// The email verification ticket from the `x-rpc-verify` response header (genshin.py
/// `ActionTicket`). With the emailed code it verifies the login; never shown.
#[derive(Clone, PartialEq, Eq)]
pub struct ActionTicket {
    risk_ticket: String,
    ticket: String,
    verify_type: String,
}

impl std::fmt::Debug for ActionTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ActionTicket { .. }")
    }
}

impl ActionTicket {
    /// genshin.py `to_rpc_verify_header`: `json.dumps` of the ticket with `verify_str`
    /// dumped to a string first.
    fn verify_header(&self) -> Result<HeaderValue> {
        let verify_str = python_object(&[
            ("ticket", Json::Str(&self.ticket)),
            ("verify_type", Json::Str(&self.verify_type)),
        ])?;
        sensitive(&python_object(&[
            ("risk_ticket", Json::Str(&self.risk_ticket)),
            ("verify_str", Json::Str(&verify_str)),
        ])?)
    }

    /// A ticket from its parts (as `x-rpc-verify` carries them).
    pub fn new(risk_ticket: &str, ticket: &str, verify_type: &str) -> Self {
        Self {
            risk_ticket: risk_ticket.into(),
            ticket: ticket.into(),
            verify_type: verify_type.into(),
        }
    }
}

/// What a successful login returns: the `stoken` (v2) and the account's ID and MID.
#[derive(Clone, PartialEq, Eq)]
pub struct LoginTokens {
    pub stoken: String,
    pub aid: String,
    pub mid: String,
}

impl std::fmt::Debug for LoginTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LoginTokens { .. }")
    }
}

/// What lets a repeated login through: a solved CAPTCHA or a verified email ticket.
#[derive(Clone, Debug)]
pub enum LoginProof {
    Captcha(CaptchaResult),
    Ticket(ActionTicket),
}

/// One answer of `appLoginByPassword`.
#[derive(Debug, PartialEq, Eq)]
pub enum LoginAnswer {
    LoggedIn(LoginTokens),
    /// `-3101`: solve this CAPTCHA, then send the login again with its result.
    Captcha(Captcha),
    /// `-3239`: HoYoverse emailed a code (the server sends the first one itself); verify it
    /// with this ticket, then send the login again with the ticket.
    Email(ActionTicket),
}

/// One answer of the email code request.
#[derive(Debug, PartialEq, Eq)]
pub enum EmailAnswer {
    Sent,
    /// `-3101`: solve this CAPTCHA, then request the code again with its result.
    Captcha(Captcha),
}

/// A client for the login requests; it sends no Cookie at all.
pub struct LoginClient {
    http: Client,
}

impl LoginClient {
    pub fn new() -> Result<Self> {
        Ok(Self::with_http(shared_http()?))
    }

    pub(super) fn with_http(http: Client) -> Self {
        Self { http }
    }

    /// Sends the login once, with a proof when HoYoverse asked for one. `device_id` must
    /// stay the same for one user: a changing one triggers the email verification on every
    /// login (genshin.py's note on `x-rpc-device_id`).
    pub async fn login(
        &self,
        device_id: &str,
        credentials: &EncryptedLogin,
        proof: Option<&LoginProof>,
    ) -> Result<LoginAnswer> {
        let request = self.prepare_login(device_id, credentials, proof, &nonce()?)?;
        let (headers, body) = read_response(request).await?;
        decode_login(&headers, &body)
    }

    /// Asks HoYoverse to email a new code for the ticket (the first one comes with the
    /// `-3239` answer), with a CAPTCHA result when the previous request asked for one.
    pub async fn send_email(
        &self,
        ticket: &ActionTicket,
        captcha: Option<&CaptchaResult>,
    ) -> Result<EmailAnswer> {
        let (headers, body) = read_response(self.prepare_send_email(ticket, captcha)?).await?;
        let retcode = retcode(&body)?;
        match retcode {
            0 => Ok(EmailAnswer::Sent),
            CAPTCHA_REQUIRED => Ok(EmailAnswer::Captcha(parse_aigis(&headers)?)),
            code => Err(Error::Upstream { code }),
        }
    }

    /// Checks the emailed code against the ticket.
    pub async fn verify_email(&self, ticket: &ActionTicket, code: &str) -> Result<()> {
        let (_, body) = read_response(self.prepare_verify_email(ticket, code)?).await?;
        match retcode(&body)? {
            0 => Ok(()),
            code => Err(Error::Upstream { code }),
        }
    }

    fn prepare_login(
        &self,
        device_id: &str,
        credentials: &EncryptedLogin,
        proof: Option<&LoginProof>,
        nonce: &(u64, String),
    ) -> Result<reqwest::RequestBuilder> {
        if device_id.is_empty()
            || device_id.len() > 64
            || !device_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("端末IDが不正です".into());
        }
        let (mut body, signed) = credentials.bodies();
        let mut request = self
            .http
            .request(Method::POST, LOGIN_URL)
            .header("x-rpc-app_id", APP_ID)
            .header("x-rpc-client_type", CLIENT_TYPE)
            .header("x-rpc-aigis_v4", "true")
            .header("x-rpc-app_version", APP_VERSION)
            .header("x-rpc-sdk_version", SDK_VERSION)
            .header("x-rpc-device_id", device_id)
            .header("ds", app_login_ds(nonce.0, &nonce.1, &signed))
            .header(CONTENT_TYPE, "application/json");
        match proof {
            Some(LoginProof::Captcha(result)) => {
                request = request.header("x-rpc-aigis", result.aigis_header()?);
            }
            Some(LoginProof::Ticket(ticket)) => {
                request = request.header("x-rpc-verify", ticket.verify_header()?);
            }
            None => {}
        }
        // Moved, not copied; reqwest's own buffer is beyond `zeroize`'s reach.
        Ok(request.body(std::mem::take(&mut *body)))
    }

    fn prepare_send_email(
        &self,
        ticket: &ActionTicket,
        captcha: Option<&CaptchaResult>,
    ) -> Result<reqwest::RequestBuilder> {
        let body = python_object(&[
            ("action_type", Json::Str("verify_for_component")),
            ("action_ticket", Json::Str(&ticket.ticket)),
        ])?;
        let mut request = self
            .http
            .request(Method::POST, SEND_EMAIL_URL)
            .header("x-rpc-app_id", APP_ID)
            .header("x-rpc-client_type", CLIENT_TYPE)
            .header(CONTENT_TYPE, "application/json");
        if let Some(result) = captcha {
            request = request.header("x-rpc-aigis", result.aigis_header()?);
        }
        Ok(request.body(body))
    }

    fn prepare_verify_email(
        &self,
        ticket: &ActionTicket,
        code: &str,
    ) -> Result<reqwest::RequestBuilder> {
        if code.is_empty() || code.len() > 16 || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err("認証コードが不正です".into());
        }
        let body = python_object(&[
            ("action_type", Json::Str("verify_for_component")),
            ("action_ticket", Json::Str(&ticket.ticket)),
            ("email_captcha", Json::Str(code)),
            ("verify_method", Json::Int(2)),
        ])?;
        Ok(self
            .http
            .request(Method::POST, VERIFY_EMAIL_URL)
            .header("x-rpc-app_id", APP_ID)
            .header("x-rpc-client_type", CLIENT_TYPE)
            .header(CONTENT_TYPE, "application/json")
            .body(body))
    }
}

fn nonce() -> Result<(u64, String)> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Clock)?
        .as_secs();
    Ok((timestamp, Alphanumeric.sample_string(&mut rand::rng(), 6)))
}

/// genshin.py `generate_app_login_ds(body)`: `t,r,md5(salt=…&t=…&r=…&b={compact body}&q=)`.
fn app_login_ds(timestamp: u64, nonce: &str, body: &str) -> String {
    // MD5 is required by HoYoverse's DS protocol, not used for security here. The input
    // holds the encrypted login, which HoYoverse would accept again: overwrite it.
    let input = Zeroizing::new(format!(
        "salt={APP_LOGIN_SALT}&t={timestamp}&r={nonce}&b={body}&q="
    ));
    let hash = md5::compute(input.as_bytes());
    format!("{timestamp},{nonce},{hash:x}")
}

fn sensitive(value: &str) -> Result<HeaderValue> {
    let mut header = HeaderValue::from_str(value).map_err(|_| "ヘッダーの値が不正です")?;
    header.set_sensitive(true);
    Ok(header)
}

/// A value that may go into a header or a hand-built JSON string unchanged.
fn header_safe(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_FIELD
        && value
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\\' | b';'))
}

enum Json<'a> {
    Str(&'a str),
    Int(i64),
}

/// Python's `json.dumps` of a flat object (`{"k": "v", "n": 2}`), so the hand-built
/// headers and bodies match genshin.py byte for byte. Only printable ASCII strings are
/// accepted, where Python and serde_json escape alike.
fn python_object(fields: &[(&str, Json<'_>)]) -> Result<String> {
    let mut out = String::from("{");
    for (index, (name, value)) in fields.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push('"');
        out.push_str(name);
        out.push_str("\": ");
        match value {
            Json::Str(text) => {
                if text.len() > 4 * MAX_FIELD || !text.bytes().all(|b| (b' '..=b'~').contains(&b)) {
                    return Err("HoYoverseへ送る値が不正です".into());
                }
                out.push_str(
                    &serde_json::to_string(text).map_err(|_| "HoYoverseへ送る値が不正です")?,
                );
            }
            Json::Int(number) => out.push_str(&number.to_string()),
        }
    }
    out.push('}');
    Ok(out)
}

fn retcode(body: &[u8]) -> Result<i64> {
    #[derive(Deserialize)]
    struct Head {
        retcode: i64,
    }
    serde_json::from_slice::<Head>(body)
        .map(|head| head.retcode)
        .map_err(|_| Error::InvalidEnvelope)
}

/// The login answer: `-3101` and `-3239` carry their challenge in a response header,
/// success carries `data.token.token` and `data.user_info.{aid,mid}`; anything else is
/// `Error::Upstream` with only the number.
fn decode_login(headers: &HeaderMap, body: &[u8]) -> Result<LoginAnswer> {
    #[derive(Deserialize)]
    struct Envelope {
        data: Option<Data>,
    }
    #[derive(Deserialize)]
    struct Data {
        token: Token,
        user_info: UserInfo,
    }
    #[derive(Deserialize)]
    struct Token {
        token: String,
    }
    #[derive(Deserialize)]
    struct UserInfo {
        aid: Value,
        mid: String,
    }
    match retcode(body)? {
        0 => {}
        CAPTCHA_REQUIRED => return Ok(LoginAnswer::Captcha(parse_aigis(headers)?)),
        EMAIL_REQUIRED => return Ok(LoginAnswer::Email(parse_verify(headers)?)),
        code => return Err(Error::Upstream { code }),
    }
    // The token is never echoed: a malformed `data` is reported without detail.
    let invalid = || Error::InvalidData("ログインの応答の形式が不正です".into());
    let envelope: Envelope = serde_json::from_slice(body).map_err(|_| invalid())?;
    let data = envelope.data.ok_or(Error::MissingData)?;
    let aid = match data.user_info.aid {
        Value::String(aid) => aid,
        Value::Number(aid) => aid.to_string(),
        _ => return Err(invalid()),
    };
    let token_ok = |value: &str| {
        !value.is_empty()
            && value.len() <= MAX_FIELD
            && value
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b';' | b'"' | b',' | b'\\'))
    };
    if !token_ok(&data.token.token)
        || !token_ok(&data.user_info.mid)
        || aid.is_empty()
        || aid.len() > 20
        || !aid.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(invalid());
    }
    Ok(LoginAnswer::LoggedIn(LoginTokens {
        stoken: data.token.token,
        aid,
        mid: data.user_info.mid,
    }))
}

/// A JSON header value whose `field` may be an object or a JSON string holding one.
fn nested(value: &Value) -> Option<Value> {
    match value {
        Value::String(text) => serde_json::from_str(text).ok(),
        Value::Object(_) => Some(value.clone()),
        _ => None,
    }
}

fn header_json(headers: &HeaderMap, name: &str) -> Result<Value> {
    let missing = || Error::InvalidData(format!("応答に{name}ヘッダーがありません"));
    let value = headers.get(name).ok_or_else(missing)?;
    let text = value.to_str().map_err(|_| missing())?;
    serde_json::from_str(text)
        .map_err(|_| Error::InvalidData(format!("{name}ヘッダーの形式が不正です")))
}

/// genshin.py `_app_login` on `-3101`: `x-rpc-aigis` is `{"session_id", "data"}`, `data`
/// possibly a JSON string; `use_v4` selects v4, whose `captcha_id` is `gt`.
fn parse_aigis(headers: &HeaderMap) -> Result<Captcha> {
    let invalid = || Error::InvalidData("x-rpc-aigisヘッダーの形式が不正です".into());
    let aigis = header_json(headers, "x-rpc-aigis")?;
    let session_id = text(&aigis, "session_id").ok_or_else(invalid)?;
    let data = aigis.get("data").and_then(nested).ok_or_else(invalid)?;
    let number = |name: &str| match data.get(name) {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::Bool(b)) => Some(i64::from(*b)),
        None => Some(0),
        _ => None,
    };
    let new_captcha = number("new_captcha").ok_or_else(invalid)?;
    let success = number("success").ok_or_else(invalid)?;
    let gt = text(&data, "gt").ok_or_else(invalid)?;
    if data.get("use_v4").and_then(Value::as_bool).unwrap_or(false) {
        Ok(Captcha::V4 {
            session_id,
            captcha_id: gt,
            risk_type: text(&data, "risk_type").ok_or_else(invalid)?,
            new_captcha,
            success,
        })
    } else {
        Ok(Captcha::V3 {
            session_id,
            gt,
            challenge: text(&data, "challenge").ok_or_else(invalid)?,
            new_captcha,
            success,
        })
    }
}

/// genshin.py `_app_login` on `-3239`: `x-rpc-verify` is `{"risk_ticket", "verify_str"}`,
/// `verify_str` possibly a JSON string of `{"ticket", "verify_type"}`.
fn parse_verify(headers: &HeaderMap) -> Result<ActionTicket> {
    let invalid = || Error::InvalidData("x-rpc-verifyヘッダーの形式が不正です".into());
    let verify = header_json(headers, "x-rpc-verify")?;
    let strategy = verify
        .get("verify_str")
        .and_then(nested)
        .ok_or_else(invalid)?;
    Ok(ActionTicket {
        risk_ticket: text(&verify, "risk_ticket").ok_or_else(invalid)?,
        ticket: text(&strategy, "ticket").ok_or_else(invalid)?,
        verify_type: text(&strategy, "verify_type").ok_or_else(invalid)?,
    })
}

/// A string field that can be sent back unchanged (see `header_safe`).
fn text(value: &Value, name: &str) -> Option<String> {
    value
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| header_safe(text))
        .map(str::to_owned)
}

#[cfg(test)]
#[path = "login_tests.rs"]
mod tests;
