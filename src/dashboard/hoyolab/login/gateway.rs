//! The HoYoverse login boundary, apart from `Gateway` so its many read-only mocks stay as
//! they are; tests script it locally, so no test reaches HoYoverse.
use attoshoyodashboard::hoyolab::{
    ActionTicket, CaptchaResult, EmailAnswer, EncryptedLogin, LoginAnswer, LoginClient, LoginProof,
    LoginTokens, RenewalCredentials, RenewedTokens, Result, TokenRenewalClient,
};
use std::future::Future;

pub(in crate::dashboard) trait LoginGateway: Send + Sync + 'static {
    /// One `appLoginByPassword` request with the owner's stable device id.
    fn login(
        &self,
        device_id: &str,
        credentials: &EncryptedLogin,
        proof: Option<&LoginProof>,
    ) -> impl Future<Output = Result<LoginAnswer>> + Send;
    /// One request for a new email code.
    fn send_email(
        &self,
        ticket: &ActionTicket,
        captcha: Option<&CaptchaResult>,
    ) -> impl Future<Output = Result<EmailAnswer>> + Send;
    /// One check of the emailed code.
    fn verify_email(
        &self,
        ticket: &ActionTicket,
        code: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    /// Mints `ltoken_v2` and `cookie_token_v2` from the login's `stoken` (the renewal
    /// endpoint wave 1 uses).
    fn mint(&self, tokens: &LoginTokens) -> impl Future<Output = Result<RenewedTokens>> + Send;
}

pub(in crate::dashboard) struct LiveLoginGateway;

impl LoginGateway for LiveLoginGateway {
    async fn login(
        &self,
        device_id: &str,
        credentials: &EncryptedLogin,
        proof: Option<&LoginProof>,
    ) -> Result<LoginAnswer> {
        LoginClient::new()?
            .login(device_id, credentials, proof)
            .await
    }
    async fn send_email(
        &self,
        ticket: &ActionTicket,
        captcha: Option<&CaptchaResult>,
    ) -> Result<EmailAnswer> {
        LoginClient::new()?.send_email(ticket, captcha).await
    }
    async fn verify_email(&self, ticket: &ActionTicket, code: &str) -> Result<()> {
        LoginClient::new()?.verify_email(ticket, code).await
    }
    async fn mint(&self, tokens: &LoginTokens) -> Result<RenewedTokens> {
        TokenRenewalClient::new(RenewalCredentials {
            stoken: &tokens.stoken,
            mid: &tokens.mid,
            account_id: &tokens.aid,
        })?
        .renew()
        .await
    }
}
