//! HoYoverse login transport: session-only routes under `/api/v1/me/hoyolab/login`, the
//! stoken removal, and typed errors. Request bodies (the password included) are passed on
//! and never logged; responses carry no password, token, ticket, upstream message or
//! retcode.
use super::App;
use crate::dashboard::{
    auth::sessions::Identity,
    error::{Error, Result},
    hoyolab::{
        login::{
            outcome::{AttemptView, Failure, LoginError, Progress},
            service::HoyoverseLogins,
        },
        store::CookieStore,
    },
};
use attoshoyodashboard::hoyolab::CaptchaResult;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Extension, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::sync::Arc;
use zeroize::{Zeroize, Zeroizing};

pub(super) fn protected_routes() -> Router<App> {
    Router::new()
        .route(
            "/api/v1/me/hoyolab/login",
            get(view).post(start).delete(cancel),
        )
        .route("/api/v1/me/hoyolab/login/captcha", post(solve_captcha))
        .route(
            "/api/v1/me/hoyolab/login/captcha/refresh",
            post(refresh_captcha),
        )
        .route("/api/v1/me/hoyolab/login/email", post(resend_code))
        .route("/api/v1/me/hoyolab/login/code", post(submit_code))
        .route(
            "/api/v1/me/hoyolab/stoken",
            put(attach_stoken).delete(remove_stoken),
        )
}

fn logins(app: &App) -> Result<&dyn HoyoverseLogins> {
    app.hoyoverse
        .as_deref()
        .ok_or(Error::Unavailable("Cookie storage is not configured"))
}

fn store(app: &App) -> Result<&CookieStore> {
    app.cookies
        .as_deref()
        .ok_or(Error::Unavailable("Cookie storage is not configured"))
}

async fn view(
    State(app): State<App>,
    Extension(actor): Extension<Arc<Identity>>,
) -> Result<Json<AttemptView>> {
    Ok(Json(logins(&app)?.view(&actor).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartInput {
    /// The HoYoverse account (usually its email address).
    account: String,
    password: String,
}

/// Parses a body that carries a secret (password, code, CAPTCHA result, stoken) without
/// axum's `Json`, whose rejection text can quote a mistyped value. Best effort: when this
/// handler owns the received bytes alone they are overwritten right after parsing; a body
/// that still shares hyper's read buffer (the usual single-frame case), hyper's buffers and
/// serde's scratch space are out of reach and are only freed.
fn parse_secret<T: DeserializeOwned>(body: Bytes) -> Option<T> {
    match body.try_into_mut() {
        Ok(mut raw) => {
            let parsed = serde_json::from_slice(&raw).ok();
            raw[..].zeroize();
            parsed
        }
        // Still shared with another handle: it cannot be overwritten from here.
        Err(shared) => serde_json::from_slice(&shared).ok(),
    }
}

async fn start(
    State(app): State<App>,
    Extension(actor): Extension<Arc<Identity>>,
    body: Bytes,
) -> Response {
    let Some(StartInput {
        account,
        mut password,
    }) = parse_secret(body)
    else {
        return failure_response(
            LoginError::Invalid("expected a JSON object with account and password").into(),
        );
    };
    let Ok(logins) = logins(&app) else {
        password.zeroize();
        return Error::Unavailable("Cookie storage is not configured").into_response();
    };
    // The service encrypts it and overwrites this buffer when the call returns.
    let result = logins
        .start(&actor, account, Zeroizing::new(password))
        .await;
    respond(&app, &actor, result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptchaInput {
    /// 3 or 4, as the CAPTCHA came.
    version: u8,
    session_id: String,
    #[serde(default)]
    geetest_challenge: Option<String>,
    #[serde(default)]
    geetest_validate: Option<String>,
    #[serde(default)]
    geetest_seccode: Option<String>,
    #[serde(default)]
    captcha_id: Option<String>,
    #[serde(default)]
    lot_number: Option<String>,
    #[serde(default)]
    pass_token: Option<String>,
    #[serde(default)]
    gen_time: Option<String>,
    #[serde(default)]
    captcha_output: Option<String>,
}

impl CaptchaInput {
    /// The widget's `getValidate()` for the CAPTCHA's version; every field required.
    fn result(self) -> Option<CaptchaResult> {
        match self.version {
            3 => Some(CaptchaResult::V3 {
                session_id: self.session_id,
                geetest_challenge: self.geetest_challenge?,
                geetest_validate: self.geetest_validate?,
                geetest_seccode: self.geetest_seccode?,
            }),
            4 => Some(CaptchaResult::V4 {
                session_id: self.session_id,
                captcha_id: self.captcha_id?,
                lot_number: self.lot_number?,
                pass_token: self.pass_token?,
                gen_time: self.gen_time?,
                captcha_output: self.captcha_output?,
            }),
            _ => None,
        }
    }
}

async fn solve_captcha(
    State(app): State<App>,
    Extension(actor): Extension<Arc<Identity>>,
    body: Bytes,
) -> Response {
    let Some(result) = parse_secret::<CaptchaInput>(body).and_then(CaptchaInput::result) else {
        return failure_response(LoginError::Invalid("incomplete CAPTCHA result").into());
    };
    match logins(&app) {
        Ok(logins) => respond(&app, &actor, logins.solve_captcha(&actor, result).await),
        Err(error) => error.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyInput {}

async fn refresh_captcha(
    State(app): State<App>,
    Extension(actor): Extension<Arc<Identity>>,
    Json(_): Json<EmptyInput>,
) -> Response {
    match logins(&app) {
        Ok(logins) => respond(&app, &actor, logins.refresh_captcha(&actor).await),
        Err(error) => error.into_response(),
    }
}

async fn resend_code(
    State(app): State<App>,
    Extension(actor): Extension<Arc<Identity>>,
    Json(_): Json<EmptyInput>,
) -> Response {
    match logins(&app) {
        Ok(logins) => respond(&app, &actor, logins.resend_code(&actor).await),
        Err(error) => error.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CodeInput {
    code: String,
}

async fn submit_code(
    State(app): State<App>,
    Extension(actor): Extension<Arc<Identity>>,
    body: Bytes,
) -> Response {
    let Some(input) = parse_secret::<CodeInput>(body) else {
        return failure_response(LoginError::Invalid("expected a JSON object with code").into());
    };
    match logins(&app) {
        Ok(logins) => respond(&app, &actor, logins.submit_code(&actor, input.code).await),
        Err(error) => error.into_response(),
    }
}

async fn cancel(
    State(app): State<App>,
    Extension(actor): Extension<Arc<Identity>>,
) -> Result<StatusCode> {
    logins(&app)?.cancel(&actor).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StokenInput {
    stoken: String,
    mid: String,
}

/// Stores a pasted stoken (v2) and MID on the verified link without contacting HoYoverse.
async fn attach_stoken(
    State(app): State<App>,
    Extension(actor): Extension<Arc<Identity>>,
    body: Bytes,
) -> Result<StatusCode> {
    let StokenInput { stoken, mid } =
        parse_secret(body).ok_or(Error::Invalid("expected a JSON object with stoken and mid"))?;
    let stoken = Zeroizing::new(stoken);
    store(&app)?.attach_stoken(&actor, &stoken, &mid).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Turns automatic renewal off: only the stoken (and its MID) is deleted.
async fn remove_stoken(
    State(app): State<App>,
    Extension(actor): Extension<Arc<Identity>>,
) -> Result<StatusCode> {
    store(&app)?.remove_stoken(&actor).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A waiting attempt or the finished link (starting the one redemption run that is due);
/// a failure with its typed code.
fn respond(
    app: &App,
    actor: &Identity,
    result: std::result::Result<Progress, Failure>,
) -> Response {
    match result {
        Ok(Progress::Waiting(view)) => Json(view).into_response(),
        Ok(Progress::Linked(linked)) => {
            let started = match (&app.redemption, linked.redemption_due) {
                (Some(runs), true) => {
                    runs.clone().trigger(actor.user.id);
                    true
                }
                _ => false,
            };
            Json(json!({
                "state": "linked",
                "hoyolab_uid": linked.hoyolab_uid,
                "newly_linked": linked.newly_linked,
                "redemption_started": started,
            }))
            .into_response()
        }
        Err(failure) => failure_response(failure),
    }
}

fn failure_response(failure: Failure) -> Response {
    let Failure { error, attempt } = failure;
    let error = match error {
        // Session, account state and storage errors keep the usual responses.
        LoginError::App(error) => return error.into_response(),
        other => other,
    };
    let (status, message) = match &error {
        LoginError::App(_) => (StatusCode::INTERNAL_SERVER_ERROR, "server operation failed"),
        LoginError::WrongCredentials => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "HoYoverse refused the account or password",
        ),
        LoginError::CaptchaFailed => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "the CAPTCHA did not pass; load a new one",
        ),
        LoginError::CodeWrong => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "the verification code is wrong",
        ),
        LoginError::RateLimited { .. } => (
            StatusCode::TOO_MANY_REQUESTS,
            "too many login attempts; try again later",
        ),
        LoginError::Mismatch { .. } => (
            StatusCode::CONFLICT,
            "the HoYoverse account is not the linked HoYoLAB account; nothing was stored",
        ),
        LoginError::Unreachable => (
            StatusCode::BAD_GATEWAY,
            "HoYoverse could not be reached; nothing was stored",
        ),
        LoginError::Unknown => (
            StatusCode::BAD_GATEWAY,
            "HoYoverse answered unexpectedly; nothing was stored",
        ),
        LoginError::NoAttempt => (StatusCode::NOT_FOUND, "no HoYoverse login is in progress"),
        LoginError::WrongStep => (
            StatusCode::CONFLICT,
            "the HoYoverse login waits for another step",
        ),
        LoginError::Busy => (
            StatusCode::CONFLICT,
            "another request of this login is running",
        ),
        LoginError::Invalid(message) => (StatusCode::BAD_REQUEST, *message),
    };
    let mut body = json!({
        "error": error.code(),
        "message": message,
        "attempt": attempt,
    });
    match &error {
        LoginError::RateLimited { retry_at } => body["retry_at"] = json!(retry_at),
        LoginError::Mismatch {
            linked_uid,
            login_uid,
        } => {
            body["hoyolab_uid"] = Value::from(linked_uid.as_str());
            body["login_uid"] = Value::from(login_uid.as_str());
        }
        _ => {}
    }
    (status, Json(body)).into_response()
}
