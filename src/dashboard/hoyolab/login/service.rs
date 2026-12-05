//! The login service: the owner's entry points (start, CAPTCHA, email code, cancel, read)
//! and their session, budget and counting rules. `flow.rs` turns HoYoverse's answers into
//! attempt steps; `binding.rs` stores a finished login on the link.
//!
//! Every entry point is session-only (`Sessions::authenticate`, which never accepts an
//! API token hash), in addition to the HTTP allow-list never naming these routes.
//!
//! The password: the start request's plaintext is RSA-encrypted to HoYoverse's key right
//! away and the plaintext buffer is zeroized when `start` returns. Only the encrypted form
//! stays, inside the attempt, until the login succeeds, fails for good, is cancelled or
//! replaced, or `ATTEMPT_TTL` passes. Nothing about it is logged or stored.
use super::{
    attempts::{ATTEMPT_TTL, Attempt, Attempts, Unavailable},
    gateway::LoginGateway,
    limits::{StartLimits, account_key},
    outcome::{AttemptView, Failure, LoginError, LoginStats, Outcome, Progress},
};
use crate::dashboard::{
    auth::{
        accounts::require_ready,
        sessions::{Identity, Sessions},
    },
    error::{Error, Result},
    hoyolab::{gateway::Gateway, store::CookieStore},
};
use attoshoyodashboard::hoyolab::{CaptchaResult, EncryptedLogin};
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;
use zeroize::Zeroizing;

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;

/// Login requests one attempt may send (the start included).
pub(super) const MAX_LOGINS: u32 = 6;
/// Email codes one attempt may check.
pub(super) const MAX_CODES: u32 = 5;
/// New email codes one attempt may request, and the wait between them.
pub(super) const MAX_RESENDS: u32 = 3;
pub(super) const RESEND_WAIT: Duration = Duration::from_secs(60);
const MAX_ACCOUNT: usize = 128;
const MAX_PASSWORD: usize = 128;

pub(in crate::dashboard) struct Logins<L: LoginGateway, G: Gateway> {
    pub(super) store: Arc<CookieStore<G>>,
    pub(super) gateway: L,
    pub(super) attempts: Arc<Attempts>,
    limits: StartLimits,
    pub(super) stats: LoginStats,
    ttl: Duration,
}

impl<L: LoginGateway, G: Gateway> Logins<L, G> {
    pub(in crate::dashboard) fn new(store: Arc<CookieStore<G>>, gateway: L) -> Self {
        Self::with_ttl(store, gateway, ATTEMPT_TTL)
    }

    pub(in crate::dashboard) fn with_ttl(
        store: Arc<CookieStore<G>>,
        gateway: L,
        ttl: Duration,
    ) -> Self {
        Self {
            store,
            gateway,
            attempts: Arc::default(),
            limits: StartLimits::default(),
            stats: LoginStats::default(),
            ttl,
        }
    }

    /// The signed-in session's owner, ready to use the service (never an API token).
    async fn session(&self, actor: &Identity) -> Result<Uuid> {
        if self.store.is_closing() {
            return Err(Error::Unavailable("server is shutting down"));
        }
        let fresh = Sessions::authenticate(&self.store.db, &actor.token_hash).await?;
        if fresh.user.id != actor.user.id {
            return Err(Error::Unauthorized);
        }
        require_ready(&fresh.user)?;
        Ok(fresh.user.id)
    }

    /// The owner's `x-rpc-device_id`: derived from the Cookie key and the user id, so it
    /// stays the same for every login of the user without being stored (a new Cookie key
    /// gives a new id, which costs one more email verification). 16 characters of
    /// `[a-z0-9]`, the form genshin.py generates.
    pub(super) fn device_id(&self, owner: Uuid) -> Result<String> {
        const ALPHABET: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";
        let mut purpose = b"hoyoverse-login-device-id:".to_vec();
        purpose.extend_from_slice(owner.as_bytes());
        let bytes = self.store.key.derive(&purpose)?;
        Ok(bytes[..16]
            .iter()
            .map(|byte| char::from(ALPHABET[usize::from(*byte) % ALPHABET.len()]))
            .collect())
    }

    /// The owner's attempt as the screen needs it.
    pub(in crate::dashboard) async fn view(&self, actor: &Identity) -> Result<AttemptView> {
        let owner = self.session(actor).await?;
        Ok(
            match self
                .attempts
                .inspect(owner, |attempt| AttemptView::of(attempt, MAX_CODES))
            {
                Ok(view) => view,
                Err(true) => AttemptView::busy(),
                Err(false) => AttemptView::none(),
            },
        )
    }

    /// Starts a login (replacing a waiting one): sends the account and password once.
    pub(in crate::dashboard) async fn start(
        &self,
        actor: &Identity,
        account: &str,
        password: Zeroizing<String>,
    ) -> std::result::Result<Progress, Failure> {
        let result = self.start_steps(actor, account, password).await;
        self.counted("start", result)
    }

    async fn start_steps(
        &self,
        actor: &Identity,
        account: &str,
        password: Zeroizing<String>,
    ) -> std::result::Result<Progress, Failure> {
        let owner = self.session(actor).await?;
        let account = account.trim();
        if account.is_empty()
            || account.len() > MAX_ACCOUNT
            || account.chars().any(char::is_control)
        {
            return Err(LoginError::Invalid("account must be 1 to 128 characters").into());
        }
        if password.is_empty() || password.len() > MAX_PASSWORD {
            return Err(LoginError::Invalid("password must be 1 to 128 bytes").into());
        }
        // A double submit is refused before it spends a start; the budget comes before
        // `begin`, so a refused start leaves the waiting attempt as it is.
        if self.attempts.is_busy(owner) {
            return Err(LoginError::Busy.into());
        }
        if let Err(at) = self
            .limits
            .admit(owner, account_key(account), Instant::now())
        {
            return Err(LoginError::RateLimited { retry_at: Some(at) }.into());
        }
        let hold = self.attempts.begin(owner).map_err(unavailable)?;
        let login = match EncryptedLogin::encrypt(account, &password) {
            Ok(login) => login,
            Err(_) => {
                self.attempts.finish(hold);
                return Err(LoginError::Invalid("account or password cannot be encrypted").into());
            }
        };
        // The plaintext is no longer needed: overwrite it before talking to HoYoverse.
        drop(password);
        let attempt = Attempt::new(login, mask(account), self.ttl);
        self.send_login(actor, hold, attempt, None, true).await
    }

    /// Sends the solved CAPTCHA with what it continues (the login or a new email code).
    pub(in crate::dashboard) async fn solve_captcha(
        &self,
        actor: &Identity,
        result: CaptchaResult,
    ) -> std::result::Result<Progress, Failure> {
        let result = self.captcha_steps(actor, Some(result)).await;
        self.counted("captcha", result)
    }

    /// Loads a new CAPTCHA (after a refused result or an expired widget).
    pub(in crate::dashboard) async fn refresh_captcha(
        &self,
        actor: &Identity,
    ) -> std::result::Result<Progress, Failure> {
        let result = self.captcha_steps(actor, None).await;
        self.counted("captcha_refresh", result)
    }

    /// Asks HoYoverse to email a new code.
    pub(in crate::dashboard) async fn resend_code(
        &self,
        actor: &Identity,
    ) -> std::result::Result<Progress, Failure> {
        let result = self.resend_steps(actor).await;
        self.counted("email_resend", result)
    }

    /// Checks the emailed code and, when it passes, sends the login with the ticket.
    pub(in crate::dashboard) async fn submit_code(
        &self,
        actor: &Identity,
        code: &str,
    ) -> std::result::Result<Progress, Failure> {
        let result = self.code_steps(actor, code).await;
        self.counted("email_code", result)
    }

    /// Drops the owner's attempt (and the encrypted login) at once.
    pub(in crate::dashboard) async fn cancel(&self, actor: &Identity) -> Result<()> {
        let owner = self.session(actor).await?;
        self.attempts.cancel(owner);
        Ok(())
    }

    /// The owner's waiting attempt for one step.
    pub(super) async fn take(
        &self,
        actor: &Identity,
    ) -> std::result::Result<(super::attempts::Hold, Attempt), Failure> {
        let owner = self.session(actor).await?;
        self.attempts
            .take(owner)
            .map_err(|why| unavailable(why).into())
    }

    /// Counts the step's outcome and logs it (no account, password or retcode here).
    fn counted(
        &self,
        step: &'static str,
        result: std::result::Result<Progress, Failure>,
    ) -> std::result::Result<Progress, Failure> {
        let outcome = Outcome::of(&result);
        if let Some(outcome) = outcome {
            self.stats.count(outcome);
        }
        tracing::info!(
            step,
            outcome = outcome.map_or("none", Outcome::label),
            error = result
                .as_ref()
                .err()
                .map_or("none", |failure| failure.error.code()),
            "HoYoverse login step"
        );
        result
    }
}

fn unavailable(why: Unavailable) -> LoginError {
    match why {
        Unavailable::Missing => LoginError::NoAttempt,
        Unavailable::Busy => LoginError::Busy,
        Unavailable::Full => LoginError::App(Error::Busy),
    }
}

/// The account with most of it hidden: `a***@example.com`, or `a***`.
fn mask(account: &str) -> String {
    let first = |text: &str| text.chars().next().map(String::from).unwrap_or_default();
    match account.rsplit_once('@') {
        Some((name, domain)) => format!("{}***@{domain}", first(name)),
        None => format!("{}***", first(account)),
    }
}

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
type StepResult = std::result::Result<Progress, Failure>;

/// The service as the HTTP layer holds it, whatever gateways it was built with (tests give
/// it local stand-ins, so no HTTP test can reach HoYoverse).
pub(in crate::dashboard) trait HoyoverseLogins: Send + Sync {
    fn view<'a>(&'a self, actor: &'a Identity) -> Boxed<'a, Result<AttemptView>>;
    fn start<'a>(
        &'a self,
        actor: &'a Identity,
        account: String,
        password: Zeroizing<String>,
    ) -> Boxed<'a, StepResult>;
    fn solve_captcha<'a>(
        &'a self,
        actor: &'a Identity,
        result: CaptchaResult,
    ) -> Boxed<'a, StepResult>;
    fn refresh_captcha<'a>(&'a self, actor: &'a Identity) -> Boxed<'a, StepResult>;
    fn resend_code<'a>(&'a self, actor: &'a Identity) -> Boxed<'a, StepResult>;
    fn submit_code<'a>(&'a self, actor: &'a Identity, code: String) -> Boxed<'a, StepResult>;
    fn cancel<'a>(&'a self, actor: &'a Identity) -> Boxed<'a, Result<()>>;
    fn stats(&self) -> &LoginStats;
}

impl<L: LoginGateway, G: Gateway> HoyoverseLogins for Logins<L, G> {
    fn view<'a>(&'a self, actor: &'a Identity) -> Boxed<'a, Result<AttemptView>> {
        Box::pin(Logins::view(self, actor))
    }
    fn start<'a>(
        &'a self,
        actor: &'a Identity,
        account: String,
        password: Zeroizing<String>,
    ) -> Boxed<'a, StepResult> {
        Box::pin(async move { Logins::start(self, actor, &account, password).await })
    }
    fn solve_captcha<'a>(
        &'a self,
        actor: &'a Identity,
        result: CaptchaResult,
    ) -> Boxed<'a, StepResult> {
        Box::pin(Logins::solve_captcha(self, actor, result))
    }
    fn refresh_captcha<'a>(&'a self, actor: &'a Identity) -> Boxed<'a, StepResult> {
        Box::pin(Logins::refresh_captcha(self, actor))
    }
    fn resend_code<'a>(&'a self, actor: &'a Identity) -> Boxed<'a, StepResult> {
        Box::pin(Logins::resend_code(self, actor))
    }
    fn submit_code<'a>(&'a self, actor: &'a Identity, code: String) -> Boxed<'a, StepResult> {
        Box::pin(async move { Logins::submit_code(self, actor, &code).await })
    }
    fn cancel<'a>(&'a self, actor: &'a Identity) -> Boxed<'a, Result<()>> {
        Box::pin(Logins::cancel(self, actor))
    }
    fn stats(&self) -> &LoginStats {
        &self.stats
    }
}
