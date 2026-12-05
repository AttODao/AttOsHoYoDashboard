//! HoYoverse's answers turned into attempt steps: what is sent again, what the owner sees
//! next, and whether the attempt stays.
//!
//! An attempt stays after a refusal the owner can answer in the same attempt (a refused
//! CAPTCHA or code, a code request HoYoverse limited, an unreachable HoYoverse while a
//! step is due). It is dropped, with the encrypted login, after a wrong password, an
//! unknown answer, a used-up budget, and once HoYoverse logged in.
use super::{
    attempts::{Attempt, CaptchaFor, Hold, Step},
    gateway::LoginGateway,
    outcome::{AttemptView, Failure, LoginError, Progress, Stage, classify},
    service::{Logins, MAX_CODES, MAX_LOGINS, MAX_RESENDS, RESEND_WAIT},
};
use crate::dashboard::{auth::sessions::Identity, hoyolab::gateway::Gateway};
use attoshoyodashboard::hoyolab::{
    ActionTicket, Captcha, CaptchaResult, EmailAnswer, Error as UpstreamError, LoginAnswer,
    LoginProof,
};
use chrono::Utc;
use std::time::Instant;

type StepResult = Result<Progress, Failure>;

impl<L: LoginGateway, G: Gateway> Logins<L, G> {
    /// Sends the login once (with `proof` after a CAPTCHA or a verified code). `starting`
    /// is true for the start, whose failures never leave an attempt.
    pub(super) async fn send_login(
        &self,
        actor: &Identity,
        hold: Hold,
        mut attempt: Attempt,
        proof: Option<LoginProof>,
        starting: bool,
    ) -> StepResult {
        if attempt.logins >= MAX_LOGINS {
            return Err(self.drop_attempt(
                hold,
                attempt,
                LoginError::RateLimited { retry_at: None },
            ));
        }
        attempt.logins += 1;
        let device = match self.device_id(actor.user.id) {
            Ok(device) => device,
            Err(error) => return Err(self.drop_attempt(hold, attempt, error.into())),
        };
        let answer = self
            .gateway
            .login(&device, &attempt.login, proof.as_ref())
            .await;
        let solved = matches!(proof, Some(LoginProof::Captcha(_)));
        match answer {
            Ok(LoginAnswer::LoggedIn(tokens)) => {
                // HoYoverse no longer needs the login: drop it before storing anything.
                drop(attempt);
                let result = self.bind(actor, hold, tokens).await;
                self.attempts.finish(hold);
                result.map(Progress::Linked).map_err(Failure::from)
            }
            Ok(LoginAnswer::Captcha(captcha)) => {
                attempt.step = Step::Captcha {
                    captcha: Some(captcha),
                    purpose: CaptchaFor::Login,
                };
                if solved {
                    // Asked again right after a result: that result did not pass.
                    Err(self.keep(hold, attempt, LoginError::CaptchaFailed))
                } else {
                    self.wait(hold, attempt)
                }
            }
            Ok(LoginAnswer::Email(ticket)) => {
                // HoYoverse emails the first code itself.
                attempt.step = Step::EmailCode { ticket };
                attempt.resend_at = Some(resend_at());
                self.wait(hold, attempt)
            }
            Err(error) => {
                self.upstream(Stage::Login, &error);
                match classify(&error, Stage::Login) {
                    LoginError::CaptchaFailed if !starting => {
                        attempt.step = Step::Captcha {
                            captcha: None,
                            purpose: CaptchaFor::Login,
                        };
                        Err(self.keep(hold, attempt, LoginError::CaptchaFailed))
                    }
                    LoginError::Unreachable if !starting => {
                        Err(self.keep(hold, attempt, LoginError::Unreachable))
                    }
                    other => Err(self.drop_attempt(hold, attempt, other)),
                }
            }
        }
    }

    /// The CAPTCHA step: with a result, sends it with what it continues; without one,
    /// asks for a new CAPTCHA the same way the previous one came.
    pub(super) async fn captcha_steps(
        &self,
        actor: &Identity,
        result: Option<CaptchaResult>,
    ) -> StepResult {
        let (hold, attempt) = self.take(actor).await?;
        let Step::Captcha { captcha, purpose } = &attempt.step else {
            return Err(self.keep(hold, attempt, LoginError::WrongStep));
        };
        if let Some(result) = &result {
            let Some(captcha) = captcha else {
                return Err(self.keep(hold, attempt, LoginError::WrongStep));
            };
            if !answers(captcha, result) {
                return Err(self.keep(
                    hold,
                    attempt,
                    LoginError::Invalid("CAPTCHA result does not match the CAPTCHA"),
                ));
            }
        }
        match purpose {
            CaptchaFor::Login => {
                self.send_login(actor, hold, attempt, result.map(LoginProof::Captcha), false)
                    .await
            }
            CaptchaFor::EmailCode(ticket) => {
                let ticket = ticket.clone();
                let mut attempt = attempt;
                // A result continues the code request it guards; a new CAPTCHA is a new
                // code request and spends the code budget like a resend.
                if result.is_none()
                    && let Err(error) = admit_code_request(&mut attempt)
                {
                    return Err(self.keep(hold, attempt, error));
                }
                // Each result is one more code request to HoYoverse: bounded like logins.
                if result.is_some() {
                    if attempt.code_captchas >= MAX_LOGINS {
                        return Err(self.drop_attempt(
                            hold,
                            attempt,
                            LoginError::RateLimited { retry_at: None },
                        ));
                    }
                    attempt.code_captchas += 1;
                }
                self.request_code(hold, attempt, ticket, result).await
            }
        }
    }

    /// A new email code, at most `MAX_RESENDS` per attempt and `RESEND_WAIT` apart.
    pub(super) async fn resend_steps(&self, actor: &Identity) -> StepResult {
        let (hold, attempt) = self.take(actor).await?;
        let Step::EmailCode { ticket } = &attempt.step else {
            return Err(self.keep(hold, attempt, LoginError::WrongStep));
        };
        let ticket = ticket.clone();
        let mut attempt = attempt;
        if let Err(error) = admit_code_request(&mut attempt) {
            return Err(self.keep(hold, attempt, error));
        }
        self.request_code(hold, attempt, ticket, None).await
    }

    /// Asks HoYoverse for a new code (with a CAPTCHA result when it asked for one). The
    /// caller has admitted the request (`admit_code_request`).
    async fn request_code(
        &self,
        hold: Hold,
        mut attempt: Attempt,
        ticket: ActionTicket,
        captcha: Option<CaptchaResult>,
    ) -> StepResult {
        let solved = captcha.is_some();
        match self.gateway.send_email(&ticket, captcha.as_ref()).await {
            Ok(EmailAnswer::Sent) => {
                attempt.step = Step::EmailCode { ticket };
                attempt.resend_at = Some(resend_at());
                self.wait(hold, attempt)
            }
            Ok(EmailAnswer::Captcha(captcha)) => {
                attempt.step = Step::Captcha {
                    captcha: Some(captcha),
                    purpose: CaptchaFor::EmailCode(ticket),
                };
                if solved {
                    Err(self.keep(hold, attempt, LoginError::CaptchaFailed))
                } else {
                    self.wait(hold, attempt)
                }
            }
            Err(error) => {
                self.upstream(Stage::SendEmail, &error);
                match classify(&error, Stage::SendEmail) {
                    LoginError::CaptchaFailed => {
                        attempt.step = Step::Captcha {
                            captcha: None,
                            purpose: CaptchaFor::EmailCode(ticket),
                        };
                        Err(self.keep(hold, attempt, LoginError::CaptchaFailed))
                    }
                    // The code already sent may still arrive: stay at the code step.
                    error @ (LoginError::RateLimited { .. } | LoginError::Unreachable) => {
                        attempt.step = Step::EmailCode { ticket };
                        Err(self.keep(hold, attempt, error))
                    }
                    other => Err(self.drop_attempt(hold, attempt, other)),
                }
            }
        }
    }

    /// Checks the code, then sends the login with the verified ticket.
    pub(super) async fn code_steps(&self, actor: &Identity, code: &str) -> StepResult {
        let code = code.trim();
        if code.is_empty() || code.len() > 16 || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(LoginError::Invalid("code must be 1 to 16 letters or digits").into());
        }
        let (hold, mut attempt) = self.take(actor).await?;
        let Step::EmailCode { ticket } = &attempt.step else {
            return Err(self.keep(hold, attempt, LoginError::WrongStep));
        };
        let ticket = ticket.clone();
        if attempt.codes >= MAX_CODES {
            return Err(self.drop_attempt(
                hold,
                attempt,
                LoginError::RateLimited { retry_at: None },
            ));
        }
        attempt.codes += 1;
        match self.gateway.verify_email(&ticket, code).await {
            Ok(()) => {
                self.send_login(
                    actor,
                    hold,
                    attempt,
                    Some(LoginProof::Ticket(ticket)),
                    false,
                )
                .await
            }
            Err(error) => {
                self.upstream(Stage::VerifyEmail, &error);
                match classify(&error, Stage::VerifyEmail) {
                    LoginError::CodeWrong if attempt.codes >= MAX_CODES => Err(self.drop_attempt(
                        hold,
                        attempt,
                        LoginError::RateLimited { retry_at: None },
                    )),
                    error @ (LoginError::CodeWrong
                    | LoginError::RateLimited { .. }
                    | LoginError::Unreachable) => Err(self.keep(hold, attempt, error)),
                    other => Err(self.drop_attempt(hold, attempt, other)),
                }
            }
        }
    }

    /// Puts the attempt back to wait for the owner. If it was cancelled, replaced or ran
    /// out of time during the request, it is gone and the owner must start again.
    fn wait(&self, hold: Hold, attempt: Attempt) -> Result<Progress, Failure> {
        let view = AttemptView::of(&attempt, MAX_CODES);
        if self.attempts.put(hold, attempt) {
            Ok(Progress::Waiting(Box::new(view)))
        } else {
            Err(LoginError::NoAttempt.into())
        }
    }

    /// A refusal the owner can answer within the attempt (unless the attempt ended during
    /// the request, as in `wait`).
    fn keep(&self, hold: Hold, attempt: Attempt, error: LoginError) -> Failure {
        let view = AttemptView::of(&attempt, MAX_CODES);
        if !self.attempts.put(hold, attempt) {
            return LoginError::NoAttempt.into();
        }
        Failure {
            error,
            attempt: Some(Box::new(view)),
        }
    }

    /// A refusal that ends the attempt (and drops the encrypted login).
    fn drop_attempt(&self, hold: Hold, attempt: Attempt, error: LoginError) -> Failure {
        drop(attempt);
        self.attempts.finish(hold);
        error.into()
    }

    /// Logs and counts an upstream failure by its number only.
    pub(super) fn upstream(&self, stage: Stage, error: &UpstreamError) {
        self.stats.retcode(stage, error);
        tracing::warn!(
            stage = ?stage,
            error = %crate::dashboard::hoyolab::gateway::error_code(error),
            "HoYoverse login request refused"
        );
    }
}

/// One more owner-initiated code request: at most `MAX_RESENDS` per attempt and
/// `RESEND_WAIT` apart; counted here, once per request the owner makes.
fn admit_code_request(attempt: &mut Attempt) -> Result<(), LoginError> {
    if attempt.resends >= MAX_RESENDS {
        return Err(LoginError::RateLimited { retry_at: None });
    }
    if let Some((at, wall)) = attempt.resend_at
        && Instant::now() < at
    {
        return Err(LoginError::RateLimited {
            retry_at: Some(wall),
        });
    }
    attempt.resends += 1;
    Ok(())
}

fn resend_at() -> (Instant, chrono::DateTime<Utc>) {
    (
        Instant::now() + RESEND_WAIT,
        Utc::now() + chrono::Duration::from_std(RESEND_WAIT).unwrap_or_default(),
    )
}

/// Whether `result` is for `captcha` (same version and session).
fn answers(captcha: &Captcha, result: &CaptchaResult) -> bool {
    match (captcha, result) {
        (
            Captcha::V3 { session_id, .. },
            CaptchaResult::V3 {
                session_id: got, ..
            },
        )
        | (
            Captcha::V4 { session_id, .. },
            CaptchaResult::V4 {
                session_id: got, ..
            },
        ) => session_id == got,
        _ => false,
    }
}
