//! What a login step returns: the attempt as the owner sees it, the typed errors, and the
//! counters for `/metrics`. Nothing here carries the password, a token, a ticket, an
//! upstream message or a retcode: numbers go only to the log and the retcode counter.
use super::attempts::{Attempt, CaptchaFor, Step};
use crate::dashboard::error::Error;
use attoshoyodashboard::hoyolab::{Captcha, Error as UpstreamError};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::{collections::BTreeMap, sync::Mutex};

/// genshin.py's `server.py` loads v3 against Geetest's default API host and v4 (the app
/// login's `use_v4`) against `HOYOLAB_GT_SERVER`.
const GEETEST_V3_API: &str = "api-na.geetest.com";
const GEETEST_V4_API: &str = "gcaptcha4.captchami.com";

/// The attempt as the owner's screen needs it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(in crate::dashboard) struct AttemptView {
    /// `none`, `captcha_required`, `email_code_required`, or `busy` while another request
    /// of the attempt runs.
    pub(in crate::dashboard) state: &'static str,
    /// When the attempt (and the password HoYoverse needs again) is dropped.
    pub(in crate::dashboard) expires_at: Option<DateTime<Utc>>,
    /// The account with most of it masked (where the code went).
    pub(in crate::dashboard) email_hint: Option<String>,
    /// The CAPTCHA to solve; null after a refused result until `refresh` loads a new one.
    pub(in crate::dashboard) captcha: Option<CaptchaView>,
    /// What the solved CAPTCHA continues: `login` or `email_code`.
    pub(in crate::dashboard) captcha_for: Option<&'static str>,
    /// No new email code before this.
    pub(in crate::dashboard) resend_available_at: Option<DateTime<Utc>>,
    /// Codes that may still be checked in this attempt.
    pub(in crate::dashboard) code_attempts_left: Option<u32>,
}

impl AttemptView {
    pub(in crate::dashboard) fn none() -> Self {
        Self::bare("none")
    }

    pub(in crate::dashboard) fn busy() -> Self {
        Self::bare("busy")
    }

    fn bare(state: &'static str) -> Self {
        Self {
            state,
            expires_at: None,
            email_hint: None,
            captcha: None,
            captcha_for: None,
            resend_available_at: None,
            code_attempts_left: None,
        }
    }

    pub(super) fn of(attempt: &Attempt, max_codes: u32) -> Self {
        let mut view = Self::bare("captcha_required");
        view.expires_at = Some(attempt.expires_at);
        view.email_hint = Some(attempt.email_hint.clone());
        match &attempt.step {
            Step::Captcha { captcha, purpose } => {
                view.captcha = captcha.as_ref().map(CaptchaView::of);
                view.captcha_for = Some(match purpose {
                    CaptchaFor::Login => "login",
                    CaptchaFor::EmailCode(_) => "email_code",
                });
            }
            Step::EmailCode { .. } => {
                view.state = "email_code_required";
                view.resend_available_at = attempt.resend_at.map(|(_, at)| at);
                view.code_attempts_left = Some(max_codes.saturating_sub(attempt.codes));
            }
        }
        view
    }
}

/// What the browser hands to Geetest's own widget (`initGeetest` / `initGeetest4`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(in crate::dashboard) struct CaptchaView {
    /// 3 or 4.
    pub(in crate::dashboard) version: u8,
    /// HoYoverse's session for this challenge; sent back with the result.
    pub(in crate::dashboard) session_id: String,
    /// v3: `gt`, `challenge`, `new_captcha`.
    pub(in crate::dashboard) gt: Option<String>,
    pub(in crate::dashboard) challenge: Option<String>,
    pub(in crate::dashboard) new_captcha: bool,
    /// v4: `captchaId`, `riskType`, and `userInfo` (`{"session_id":…}`, as genshin.py
    /// passes it for the app login).
    pub(in crate::dashboard) captcha_id: Option<String>,
    pub(in crate::dashboard) risk_type: Option<String>,
    pub(in crate::dashboard) user_info: Option<String>,
    /// Geetest's API host for `api_server` / `apiServers`.
    pub(in crate::dashboard) api_server: &'static str,
}

impl CaptchaView {
    fn of(captcha: &Captcha) -> Self {
        match captcha {
            Captcha::V3 {
                session_id,
                gt,
                challenge,
                new_captcha,
                ..
            } => Self {
                version: 3,
                session_id: session_id.clone(),
                gt: Some(gt.clone()),
                challenge: Some(challenge.clone()),
                new_captcha: *new_captcha != 0,
                captcha_id: None,
                risk_type: None,
                user_info: None,
                api_server: GEETEST_V3_API,
            },
            Captcha::V4 {
                session_id,
                captcha_id,
                risk_type,
                new_captcha,
                ..
            } => Self {
                version: 4,
                session_id: session_id.clone(),
                gt: None,
                challenge: None,
                new_captcha: *new_captcha != 0,
                captcha_id: Some(captcha_id.clone()),
                risk_type: Some(risk_type.clone()),
                user_info: Some(serde_json::json!({ "session_id": session_id }).to_string()),
                api_server: GEETEST_V4_API,
            },
        }
    }
}

/// A finished login: the link is verified and carries the `stoken`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::dashboard) struct Linked {
    pub(in crate::dashboard) hoyolab_uid: String,
    /// The login created the link (the user had no verified link before).
    pub(in crate::dashboard) newly_linked: bool,
    /// Codes are waiting for the owner, so the caller starts one redemption run.
    pub(in crate::dashboard) redemption_due: bool,
}

#[derive(Debug)]
pub(in crate::dashboard) enum Progress {
    /// HoYoverse waits for the owner (a CAPTCHA or an email code).
    Waiting(Box<AttemptView>),
    Linked(Linked),
}

/// Why a step stopped.
#[derive(Debug)]
pub(in crate::dashboard) enum LoginError {
    /// HoYoverse refused the account or password.
    WrongCredentials,
    /// HoYoverse refused the CAPTCHA result.
    CaptchaFailed,
    /// HoYoverse refused the email code.
    CodeWrong,
    /// Too many starts, codes or code requests here, or HoYoverse limited the account;
    /// `retry_at` only when AHD knows it.
    RateLimited {
        retry_at: Option<DateTime<Utc>>,
    },
    /// The login's account is not the linked one; nothing was stored.
    Mismatch {
        linked_uid: String,
        login_uid: String,
    },
    /// HoYoverse or HoYoLAB could not be reached; nothing was stored.
    Unreachable,
    /// An answer AHD does not know, or the minted tokens failed the identity check;
    /// nothing was stored. The retcode is only in the log and `/metrics`.
    Unknown,
    /// No attempt: never started, cancelled, finished or expired.
    NoAttempt,
    /// The attempt waits for something else (e.g. a code while a CAPTCHA is due).
    WrongStep,
    /// Another request of the same attempt is running.
    Busy,
    Invalid(&'static str),
    /// Session, account state, storage: the usual error handling.
    App(Error),
}

impl From<Error> for LoginError {
    fn from(error: Error) -> Self {
        Self::App(error)
    }
}

impl LoginError {
    /// The API's `error` code.
    pub(in crate::dashboard) fn code(&self) -> &'static str {
        match self {
            Self::WrongCredentials => "wrong_credentials",
            Self::CaptchaFailed => "captcha_failed",
            Self::CodeWrong => "code_wrong",
            Self::RateLimited { .. } => "rate_limited",
            Self::Mismatch { .. } => "account_mismatch",
            Self::Unreachable => "upstream_unreachable",
            Self::Unknown => "upstream_unknown",
            Self::NoAttempt => "login_not_started",
            Self::WrongStep => "wrong_step",
            Self::Busy => "login_busy",
            Self::Invalid(_) => "invalid_input",
            Self::App(_) => "app",
        }
    }

    /// The `/metrics` outcome; None for refusals that never reached HoYoverse.
    fn outcome(&self) -> Option<Outcome> {
        match self {
            Self::WrongCredentials => Some(Outcome::WrongCredentials),
            Self::Mismatch { .. } => Some(Outcome::Mismatch),
            Self::RateLimited { .. } => Some(Outcome::RateLimited),
            Self::CaptchaFailed | Self::CodeWrong | Self::Unreachable | Self::Unknown => {
                Some(Outcome::Failed)
            }
            // A refused session or account state never reached HoYoverse.
            Self::App(
                Error::Unauthorized
                | Error::Forbidden
                | Error::PasswordChangeRequired
                | Error::InitialSetupRequired,
            ) => None,
            Self::App(_) => Some(Outcome::Failed),
            Self::NoAttempt | Self::WrongStep | Self::Busy | Self::Invalid(_) => None,
        }
    }
}

/// A stopped step, with the attempt when the owner can go on with it.
#[derive(Debug)]
pub(in crate::dashboard) struct Failure {
    pub(in crate::dashboard) error: LoginError,
    pub(in crate::dashboard) attempt: Option<Box<AttemptView>>,
}

impl From<LoginError> for Failure {
    fn from(error: LoginError) -> Self {
        Self {
            error,
            attempt: None,
        }
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        LoginError::App(error).into()
    }
}

/// Where an upstream answer came from (the retcode counter's `step` label).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    Login,
    SendEmail,
    VerifyEmail,
    Mint,
    /// HoYoLAB's identity and role checks of the minted tokens.
    Verify,
}

impl Stage {
    fn label(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::SendEmail => "send_email",
            Self::VerifyEmail => "verify_email",
            Self::Mint => "mint",
            Self::Verify => "verify",
        }
    }
}

/// genshin.py `errors.py`: `AccountLoginFail` (-3004, -3208), `AccountDoesNotExist`
/// (-3203), `AccountHasLocked` (-3202), `VerificationCodeRateLimited` (-3206),
/// `GeetestFailed` (-3102), `WrongOTP` (-3205). Everything else is unknown.
pub(super) fn classify(error: &UpstreamError, stage: Stage) -> LoginError {
    match error {
        UpstreamError::Network | UpstreamError::ResponseRead => LoginError::Unreachable,
        UpstreamError::Http(429) => LoginError::RateLimited { retry_at: None },
        UpstreamError::Http(500..=599) => LoginError::Unreachable,
        UpstreamError::Upstream { code } => match (code, stage) {
            (-3004 | -3208 | -3203, Stage::Login) => LoginError::WrongCredentials,
            (-3202 | -3206, _) => LoginError::RateLimited { retry_at: None },
            (-3102, Stage::Login | Stage::SendEmail) => LoginError::CaptchaFailed,
            (-3205, Stage::VerifyEmail) => LoginError::CodeWrong,
            _ => LoginError::Unknown,
        },
        _ => LoginError::Unknown,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Linked,
    CaptchaRequired,
    EmailRequired,
    WrongCredentials,
    Mismatch,
    RateLimited,
    Failed,
}

impl Outcome {
    const ALL: [Self; 7] = [
        Self::Linked,
        Self::CaptchaRequired,
        Self::EmailRequired,
        Self::WrongCredentials,
        Self::Mismatch,
        Self::RateLimited,
        Self::Failed,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Linked => "linked",
            Self::CaptchaRequired => "captcha_required",
            Self::EmailRequired => "email_required",
            Self::WrongCredentials => "wrong_credentials",
            Self::Mismatch => "mismatch",
            Self::RateLimited => "rate_limited",
            Self::Failed => "failed",
        }
    }

    pub(super) fn of(result: &Result<Progress, Failure>) -> Option<Self> {
        match result {
            Ok(Progress::Linked(_)) => Some(Self::Linked),
            Ok(Progress::Waiting(view)) if view.state == "email_code_required" => {
                Some(Self::EmailRequired)
            }
            Ok(Progress::Waiting(_)) => Some(Self::CaptchaRequired),
            Err(failure) => failure.error.outcome(),
        }
    }
}

/// Login steps and upstream retcodes since start (`/metrics`).
#[derive(Default)]
pub(in crate::dashboard) struct LoginStats {
    outcomes: Mutex<BTreeMap<&'static str, u64>>,
    retcodes: Mutex<BTreeMap<(&'static str, i64), u64>>,
}

impl LoginStats {
    pub(super) fn count(&self, outcome: Outcome) {
        *self
            .outcomes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(outcome.label())
            .or_default() += 1;
    }

    /// Every HoYoverse answer with a non-zero retcode other than the CAPTCHA and email
    /// challenges, so the operator can tell a live failure apart afterwards.
    pub(super) fn retcode(&self, stage: Stage, error: &UpstreamError) {
        if let UpstreamError::Upstream { code } = error {
            *self
                .retcodes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .entry((stage.label(), *code))
                .or_default() += 1;
        }
    }

    /// `(outcome, count)` for every outcome.
    pub(in crate::dashboard) fn outcomes(&self) -> Vec<(&'static str, u64)> {
        let counts = self
            .outcomes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Outcome::ALL
            .iter()
            .map(|outcome| {
                (
                    outcome.label(),
                    counts.get(outcome.label()).copied().unwrap_or(0),
                )
            })
            .collect()
    }

    /// `(step, retcode, count)` seen so far.
    pub(in crate::dashboard) fn retcodes(&self) -> Vec<(&'static str, i64, u64)> {
        self.retcodes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|((step, code), count)| (*step, *code, *count))
            .collect()
    }
}
