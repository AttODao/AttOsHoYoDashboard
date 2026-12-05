//! Typed upstream boundary; the same business workflows are tested with a local mock.
use super::credentials::Credentials;
use attoshoyodashboard::{
    challenge::Challenge,
    game::{GameKind, Genshin, Starrail},
    hoyolab::{
        HoyolabClient, RecordAccount, RedemptionAnswer, RedemptionClient, RedemptionRequest,
        RenewedTokens, Result, TokenRenewalClient,
    },
    models::account::Account,
};
use serde_json::Value;
use std::future::Future;

pub(in crate::dashboard) struct DailyState {
    pub is_sign: bool,
    pub total_sign_day: i64,
}
pub(in crate::dashboard) struct DailyAward {
    pub name: String,
    pub count: i64,
    pub icon: String,
}
pub(in crate::dashboard) struct SignState {
    pub requires_verification: Option<bool>,
}

pub(in crate::dashboard) trait Gateway: Send + Sync + 'static {
    fn identity(
        &self,
        cookie: &Credentials,
    ) -> impl Future<Output = Result<(String, String)>> + Send;
    fn roles(&self, cookie: &Credentials) -> impl Future<Output = Result<Vec<Account>>> + Send;
    fn note(
        &self,
        cookie: &Credentials,
        game: GameKind,
        account: &RecordAccount,
    ) -> impl Future<Output = Result<Value>> + Send;
    /// The current period of one endgame mode, as raw upstream `data` (GET only).
    fn challenge(
        &self,
        cookie: &Credentials,
        challenge: Challenge,
        account: &RecordAccount,
    ) -> impl Future<Output = Result<Value>> + Send;
    /// The account's event and banner calendar, as raw upstream `data` (read-only).
    fn calendar(
        &self,
        cookie: &Credentials,
        game: GameKind,
        account: &RecordAccount,
    ) -> impl Future<Output = Result<Value>> + Send;
    fn daily(
        &self,
        cookie: &Credentials,
        game: GameKind,
    ) -> impl Future<Output = Result<DailyState>> + Send;
    fn sign(
        &self,
        cookie: &Credentials,
        game: GameKind,
    ) -> impl Future<Output = Result<SignState>> + Send;
    /// This month's check-in rewards, in claim order (GET only).
    fn awards(
        &self,
        cookie: &Credentials,
        game: GameKind,
    ) -> impl Future<Output = Result<Vec<DailyAward>>> + Send;
    /// Mints a fresh `ltoken_v2` and `cookie_token_v2` from the credentials' `stoken`: one
    /// request to HoYoverse's passport service. Stand-ins that do not script it fail.
    fn renew(&self, cookie: &Credentials) -> impl Future<Output = Result<RenewedTokens>> + Send {
        let _ = cookie;
        async { Err::<RenewedTokens, _>("token renewal is not scripted".into()) }
    }
}

pub(in crate::dashboard) struct LiveGateway;
impl Gateway for LiveGateway {
    async fn identity(&self, cookie: &Credentials) -> Result<(String, String)> {
        let client = HoyolabClient::new(cookie.as_str())?;
        Ok((
            client.account_identity().await?,
            client.community_identity().await?,
        ))
    }
    async fn roles(&self, cookie: &Credentials) -> Result<Vec<Account>> {
        HoyolabClient::new(cookie.as_str())?.accounts().await
    }
    async fn note(
        &self,
        cookie: &Credentials,
        game: GameKind,
        account: &RecordAccount,
    ) -> Result<Value> {
        let client = HoyolabClient::new(cookie.as_str())?;
        match game {
            GameKind::Genshin(_) => {
                serde_json::to_value(client.daily_note(Genshin, account).await?)
            }
            GameKind::Starrail(_) => {
                serde_json::to_value(client.daily_note(Starrail, account).await?)
            }
        }
        .map_err(|_| "typed note serialization failed".into())
    }
    async fn challenge(
        &self,
        cookie: &Credentials,
        challenge: Challenge,
        account: &RecordAccount,
    ) -> Result<Value> {
        HoyolabClient::new(cookie.as_str())?
            .challenge(challenge, account)
            .await
    }
    async fn calendar(
        &self,
        cookie: &Credentials,
        game: GameKind,
        account: &RecordAccount,
    ) -> Result<Value> {
        HoyolabClient::new(cookie.as_str())?
            .event_calendar(game, account)
            .await
    }
    async fn daily(&self, cookie: &Credentials, game: GameKind) -> Result<DailyState> {
        let client = HoyolabClient::new(cookie.as_str())?;
        Ok(match game {
            GameKind::Genshin(_) => {
                let state = client.daily_info(Genshin).await?;
                DailyState {
                    is_sign: state.is_sign,
                    total_sign_day: state.total_sign_day,
                }
            }
            GameKind::Starrail(_) => {
                let state = client.daily_info(Starrail).await?;
                DailyState {
                    is_sign: state.is_sign,
                    total_sign_day: state.total_sign_day,
                }
            }
        })
    }
    async fn sign(&self, cookie: &Credentials, game: GameKind) -> Result<SignState> {
        let client = HoyolabClient::new(cookie.as_str())?;
        let state = match game {
            GameKind::Genshin(_) => client.daily_sign(Genshin).await?,
            GameKind::Starrail(_) => client.daily_sign(Starrail).await?,
        };
        Ok(SignState {
            requires_verification: state.requires_verification(),
        })
    }
    async fn awards(&self, cookie: &Credentials, game: GameKind) -> Result<Vec<DailyAward>> {
        let client = HoyolabClient::new(cookie.as_str())?;
        let home = match game {
            GameKind::Genshin(_) => client.daily_home(Genshin).await?,
            GameKind::Starrail(_) => client.daily_home(Starrail).await?,
        };
        Ok(home
            .awards
            .into_iter()
            .map(|award| DailyAward {
                name: award.name,
                count: award.cnt,
                icon: award.icon,
            })
            .collect())
    }
    async fn renew(&self, cookie: &Credentials) -> Result<RenewedTokens> {
        let credentials = cookie.renewal_credentials().ok_or("Cookie has no stoken")?;
        TokenRenewalClient::new(credentials)?.renew().await
    }
}

/// The redemption endpoints, apart from `Gateway` so its many read-only mocks stay as they
/// are. One call is one request that may redeem the code.
pub(in crate::dashboard) trait RedeemGateway: Send + Sync + 'static {
    fn redeem(
        &self,
        cookie: &Credentials,
        request: RedemptionRequest<'_>,
    ) -> impl Future<Output = Result<RedemptionAnswer>> + Send;
}

pub(in crate::dashboard) struct LiveRedeemGateway;
impl RedeemGateway for LiveRedeemGateway {
    async fn redeem(
        &self,
        cookie: &Credentials,
        request: RedemptionRequest<'_>,
    ) -> Result<RedemptionAnswer> {
        let header = cookie
            .redemption()
            .ok_or("Cookie has no redemption credentials")?;
        RedemptionClient::new(header)?.redeem(&request).await
    }
}

pub(in crate::dashboard) fn game(raw: &str) -> crate::dashboard::error::Result<GameKind> {
    match raw {
        "genshin" => Ok(GameKind::Genshin(Genshin)),
        "starrail" => Ok(GameKind::Starrail(Starrail)),
        _ => Err(crate::dashboard::error::Error::Invalid("unknown game")),
    }
}

pub(in crate::dashboard) fn error_code(error: &attoshoyodashboard::hoyolab::Error) -> String {
    use attoshoyodashboard::hoyolab::Error::*;
    match error {
        Upstream { code } => format!("upstream:{code}"),
        Http(status) => format!("http:{status}"),
        Network | ResponseRead => "network".into(),
        _ => "upstream_data".into(),
    }
}
pub(in crate::dashboard) fn cookie_invalid(error: &attoshoyodashboard::hoyolab::Error) -> bool {
    matches!(
        error,
        attoshoyodashboard::hoyolab::Error::Upstream {
            code: -100 | 10001 | -1071
        }
    )
}
pub(in crate::dashboard) fn transient(error: &attoshoyodashboard::hoyolab::Error) -> bool {
    matches!(
        error,
        attoshoyodashboard::hoyolab::Error::Network
            | attoshoyodashboard::hoyolab::Error::ResponseRead
            | attoshoyodashboard::hoyolab::Error::Http(500..=599)
    )
}
