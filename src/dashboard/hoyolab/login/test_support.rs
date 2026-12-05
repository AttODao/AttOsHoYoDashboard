//! A scripted HoYoverse for login tests (answers queued per request kind, every request
//! recorded, never a credential value) and a HoYoLAB that checks the minted tokens.
use super::gateway::LoginGateway;
use crate::dashboard::hoyolab::{
    credentials::Credentials,
    gateway::{DailyAward, DailyState, Gateway, SignState},
};
use attoshoyodashboard::{
    challenge::Challenge,
    game::GameKind,
    hoyolab::{
        ActionTicket, Captcha, CaptchaResult, EmailAnswer, EncryptedLogin, Error as UpstreamError,
        LoginAnswer, LoginProof, LoginTokens, RecordAccount, RenewedTokens,
        Result as UpstreamResult,
    },
    models::account::Account,
};
use serde_json::Value;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

/// HoYoLAB for the minted tokens: both identity endpoints name `identity` (by default the
/// tokens' own claim) or fail with `failure`; one Genshin role. Nothing else is expected.
#[derive(Clone, Default)]
pub(in crate::dashboard) struct Hoyolab {
    pub(in crate::dashboard) identity: Arc<Mutex<Option<String>>>,
    pub(in crate::dashboard) failure: Arc<Mutex<Option<UpstreamError>>>,
    pub(in crate::dashboard) checked: Arc<Mutex<Vec<String>>>,
}

impl Hoyolab {
    fn check(&self, cookie: &Credentials) -> UpstreamResult<String> {
        self.checked
            .lock()
            .unwrap()
            .push(cookie.as_str().to_owned());
        if let Some(error) = self.failure.lock().unwrap().clone() {
            return Err(error);
        }
        Ok(self
            .identity
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| cookie.claimed_uid().to_owned()))
    }
}

impl Gateway for Hoyolab {
    async fn identity(&self, cookie: &Credentials) -> UpstreamResult<(String, String)> {
        let uid = self.check(cookie)?;
        Ok((uid.clone(), uid))
    }
    async fn roles(&self, cookie: &Credentials) -> UpstreamResult<Vec<Account>> {
        self.check(cookie)?;
        Ok(vec![Account {
            game_biz: "hk4e_global".into(),
            region: "os_asia".into(),
            game_uid: "800000001".into(),
            nickname: String::new(),
            level: 60,
        }])
    }
    async fn note(&self, _: &Credentials, _: GameKind, _: &RecordAccount) -> UpstreamResult<Value> {
        panic!("no read is expected during a login")
    }
    async fn challenge(
        &self,
        _: &Credentials,
        _: Challenge,
        _: &RecordAccount,
    ) -> UpstreamResult<Value> {
        panic!("no read is expected during a login")
    }
    async fn calendar(
        &self,
        _: &Credentials,
        _: GameKind,
        _: &RecordAccount,
    ) -> UpstreamResult<Value> {
        panic!("no read is expected during a login")
    }
    async fn daily(&self, _: &Credentials, _: GameKind) -> UpstreamResult<DailyState> {
        panic!("no read is expected during a login")
    }
    async fn sign(&self, _: &Credentials, _: GameKind) -> UpstreamResult<SignState> {
        panic!("no check-in is expected during a login")
    }
    async fn awards(&self, _: &Credentials, _: GameKind) -> UpstreamResult<Vec<DailyAward>> {
        panic!("no read is expected during a login")
    }
}

/// What one recorded request was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::dashboard) enum Sent {
    /// A login with the device id and the proof kind (`none`, `captcha`, `ticket`).
    Login(String, &'static str),
    SendEmail {
        captcha: bool,
    },
    VerifyEmail(String),
    Mint {
        aid: String,
    },
}

#[derive(Clone, Default)]
pub(in crate::dashboard) struct ScriptedLogin {
    logins: Arc<Mutex<VecDeque<UpstreamResult<LoginAnswer>>>>,
    emails: Arc<Mutex<VecDeque<UpstreamResult<EmailAnswer>>>>,
    verifies: Arc<Mutex<VecDeque<UpstreamResult<()>>>>,
    mints: Arc<Mutex<VecDeque<UpstreamResult<RenewedTokens>>>>,
    sent: Arc<Mutex<Vec<Sent>>>,
}

pub(in crate::dashboard) fn v3_captcha(session: &str) -> Captcha {
    Captcha::V3 {
        session_id: session.into(),
        gt: "synthetic-gt".into(),
        challenge: format!("synthetic-challenge-{session}"),
        new_captcha: 1,
        success: 1,
    }
}

pub(in crate::dashboard) fn v4_captcha(session: &str) -> Captcha {
    Captcha::V4 {
        session_id: session.into(),
        captcha_id: "synthetic-captcha-id".into(),
        risk_type: "slide".into(),
        new_captcha: 1,
        success: 1,
    }
}

pub(in crate::dashboard) fn v3_result(session: &str) -> CaptchaResult {
    CaptchaResult::V3 {
        session_id: session.into(),
        geetest_challenge: "c".into(),
        geetest_validate: "v".into(),
        geetest_seccode: "v|jordan".into(),
    }
}

pub(in crate::dashboard) fn ticket() -> ActionTicket {
    ActionTicket::new("synthetic-risk", "synthetic-ticket", "2")
}

pub(in crate::dashboard) fn logged_in(aid: &str) -> LoginAnswer {
    LoginAnswer::LoggedIn(LoginTokens {
        stoken: format!("v2_synthetic-login-stoken-{aid}"),
        aid: aid.into(),
        mid: "synthetic_login_mid".into(),
    })
}

pub(in crate::dashboard) fn upstream(code: i64) -> UpstreamError {
    UpstreamError::Upstream { code }
}

impl ScriptedLogin {
    pub(in crate::dashboard) fn login(&self, answer: UpstreamResult<LoginAnswer>) -> &Self {
        self.logins.lock().unwrap().push_back(answer);
        self
    }
    pub(in crate::dashboard) fn email(&self, answer: UpstreamResult<EmailAnswer>) -> &Self {
        self.emails.lock().unwrap().push_back(answer);
        self
    }
    pub(in crate::dashboard) fn verify(&self, answer: UpstreamResult<()>) -> &Self {
        self.verifies.lock().unwrap().push_back(answer);
        self
    }
    pub(in crate::dashboard) fn mint(&self, answer: UpstreamResult<RenewedTokens>) -> &Self {
        self.mints.lock().unwrap().push_back(answer);
        self
    }
    pub(in crate::dashboard) fn sent(&self) -> Vec<Sent> {
        self.sent.lock().unwrap().clone()
    }
}

fn next<T>(queue: &Mutex<VecDeque<UpstreamResult<T>>>, what: &str) -> UpstreamResult<T> {
    queue
        .lock()
        .unwrap()
        .pop_front()
        .unwrap_or_else(|| Err(format!("no scripted {what}").into()))
}

impl LoginGateway for ScriptedLogin {
    async fn login(
        &self,
        device_id: &str,
        credentials: &EncryptedLogin,
        proof: Option<&LoginProof>,
    ) -> UpstreamResult<LoginAnswer> {
        let _ = credentials;
        let kind = match proof {
            None => "none",
            Some(LoginProof::Captcha(_)) => "captcha",
            Some(LoginProof::Ticket(_)) => "ticket",
        };
        self.sent
            .lock()
            .unwrap()
            .push(Sent::Login(device_id.to_owned(), kind));
        next(&self.logins, "login")
    }
    async fn send_email(
        &self,
        _: &ActionTicket,
        captcha: Option<&CaptchaResult>,
    ) -> UpstreamResult<EmailAnswer> {
        self.sent.lock().unwrap().push(Sent::SendEmail {
            captcha: captcha.is_some(),
        });
        next(&self.emails, "email")
    }
    async fn verify_email(&self, _: &ActionTicket, code: &str) -> UpstreamResult<()> {
        self.sent
            .lock()
            .unwrap()
            .push(Sent::VerifyEmail(code.to_owned()));
        next(&self.verifies, "verify")
    }
    async fn mint(&self, tokens: &LoginTokens) -> UpstreamResult<RenewedTokens> {
        self.sent.lock().unwrap().push(Sent::Mint {
            aid: tokens.aid.clone(),
        });
        self.mints.lock().unwrap().pop_front().unwrap_or_else(|| {
            Ok(RenewedTokens {
                ltoken_v2: format!("v2_minted-ltoken-{}", tokens.aid),
                cookie_token_v2: format!("minted-cookie-token-{}", tokens.aid),
            })
        })
    }
}
