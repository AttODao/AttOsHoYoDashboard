//! HoYoverse login routes: session-only, Origin-bound, typed errors, no secret in any
//! response, and the stoken removal. HoYoverse and HoYoLAB are local stand-ins.
use super::*;
use crate::dashboard::{
    codes::test_support::test_key,
    hoyolab::{
        login::test_support::{ScriptedLogin, logged_in, ticket, upstream, v3_captcha},
        test_support::stoken_link,
    },
    test_support::TestDatabase,
};
use attoshoyodashboard::hoyolab::LoginAnswer;

const PASSWORD: &str = "synthetic-password-value";

fn start_body() -> Value {
    json!({"account": "someone@example.test", "password": PASSWORD})
}

fn bearer(method: &str, path: &str, token: &str, body: Option<Value>) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    let body = match body {
        Some(body) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    builder.body(body).unwrap()
}

async fn token(app: &App, session: &str, scope: &str) -> String {
    let response = call(
        app,
        request(
            "POST",
            "/api/v1/me/api-tokens",
            Some(session),
            Some(json!({"name": "tool", "scope": scope})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    body(response).await["token"].as_str().unwrap().to_owned()
}

/// The body, checked to carry neither the password nor a retcode-like number.
async fn clean(response: Response) -> Value {
    let data = body(response).await;
    let text = data.to_string();
    assert!(!text.contains(PASSWORD), "{text}");
    for retcode in ["3101", "3239", "3208", "3205", "9999", "-100"] {
        assert!(!text.contains(retcode), "{text}");
    }
    data
}

#[tokio::test]
async fn a_session_links_through_captcha_and_email_code() {
    let db = TestDatabase::new().await;
    let (accounts, actor) = db.ready_admin().await;
    let hoyoverse = ScriptedLogin::default();
    hoyoverse
        .login(Ok(LoginAnswer::Captcha(v3_captcha("s1"))))
        .login(Ok(LoginAnswer::Email(ticket())))
        .login(Ok(logged_in("42")));
    hoyoverse.verify(Err(upstream(-3205))).verify(Ok(()));
    let app = app_with(accounts, hoyoverse);
    let session = cookie(&app, actor.user.id).await;
    let path = "/api/v1/me/hoyolab/login";

    let response = call(&app, request("GET", path, Some(&session), None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(clean(response).await["state"], "none");

    let response = call(
        &app,
        request("POST", path, Some(&session), Some(start_body())),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let data = clean(response).await;
    assert_eq!(data["state"], "captcha_required");
    assert_eq!(data["captcha_for"], "login");
    assert_eq!(data["email_hint"], "s***@example.test");
    assert_eq!(data["captcha"]["version"], 3);
    assert_eq!(data["captcha"]["session_id"], "s1");
    assert_eq!(data["captcha"]["gt"], "synthetic-gt");
    assert_eq!(data["captcha"]["api_server"], "api-na.geetest.com");
    assert!(data["expires_at"].is_string());
    let response = call(&app, request("GET", path, Some(&session), None)).await;
    assert_eq!(clean(response).await, data);

    // An incomplete result is refused before anything is sent.
    error(
        call(
            &app,
            request(
                "POST",
                "/api/v1/me/hoyolab/login/captcha",
                Some(&session),
                Some(json!({"version": 3, "session_id": "s1", "geetest_challenge": "c"})),
            ),
        )
        .await,
        StatusCode::BAD_REQUEST,
        "invalid_input",
    )
    .await;
    let response = call(
        &app,
        request(
            "POST",
            "/api/v1/me/hoyolab/login/captcha",
            Some(&session),
            Some(json!({"version": 3, "session_id": "s1", "geetest_challenge": "c", "geetest_validate": "v", "geetest_seccode": "v|jordan"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let data = clean(response).await;
    assert_eq!(data["state"], "email_code_required");
    assert!(data["resend_available_at"].is_string());
    assert_eq!(data["code_attempts_left"], 5);

    // The first code came with the answer: a new one only after the wait.
    let response = call(
        &app,
        request(
            "POST",
            "/api/v1/me/hoyolab/login/email",
            Some(&session),
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    let data = clean(response).await;
    assert_eq!(data["error"], "rate_limited");
    assert!(data["retry_at"].is_string());
    assert_eq!(data["attempt"]["state"], "email_code_required");

    let code = |value: &str| {
        request(
            "POST",
            "/api/v1/me/hoyolab/login/code",
            Some(&session),
            Some(json!({"code": value})),
        )
    };
    let response = call(&app, code("000000")).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let data = clean(response).await;
    assert_eq!(data["error"], "code_wrong");
    assert_eq!(data["attempt"]["code_attempts_left"], 4);

    let response = call(&app, code("123456")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        clean(response).await,
        json!({"state": "linked", "hoyolab_uid": "42", "newly_linked": true, "redemption_started": false})
    );
    let status = body(
        call(
            &app,
            request("GET", "/api/v1/me/hoyolab", Some(&session), None),
        )
        .await,
    )
    .await;
    assert_eq!(status["status"], "verified");
    assert_eq!(status["setup_complete"], true);
    assert_eq!(status["renewal_credentials"], true);
    assert_eq!(status["remedy"], Value::Null);
    assert!(!status.to_string().contains("synthetic-login-stoken"));
    assert_eq!(
        clean(call(&app, request("GET", path, Some(&session), None)).await).await["state"],
        "none"
    );

    // `/metrics` counts the steps, every outcome from the start.
    let response = call(
        &app,
        Request::builder()
            .uri("/metrics")
            .header(header::AUTHORIZATION, "Bearer synthetic-metrics-token")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    let text = String::from_utf8(
        to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    for line in [
        "ahd_hoyoverse_logins_total{outcome=\"linked\"} 1",
        "ahd_hoyoverse_logins_total{outcome=\"captcha_required\"} 1",
        "ahd_hoyoverse_logins_total{outcome=\"email_required\"} 1",
        "ahd_hoyoverse_logins_total{outcome=\"wrong_credentials\"} 0",
        "ahd_hoyoverse_logins_total{outcome=\"mismatch\"} 0",
        "ahd_hoyoverse_logins_total{outcome=\"rate_limited\"} 1",
        "ahd_hoyoverse_logins_total{outcome=\"failed\"} 1",
        "ahd_hoyoverse_login_retcodes_total{step=\"verify_email\",retcode=\"-3205\"} 1",
    ] {
        assert!(text.lines().any(|l| l == line), "{line}\n{text}");
    }
}

#[tokio::test]
async fn errors_are_typed_and_carry_no_upstream_number() {
    let db = TestDatabase::new().await;
    let (accounts, actor) = db.ready_admin().await;
    let hoyoverse = ScriptedLogin::default();
    hoyoverse
        .login(Err(upstream(-3208)))
        .login(Err(upstream(-9999)))
        .login(Err(attoshoyodashboard::hoyolab::Error::Network))
        .login(Ok(logged_in("77")));
    let app = app_with(accounts, hoyoverse);
    let session = cookie(&app, actor.user.id).await;
    let start = || {
        request(
            "POST",
            "/api/v1/me/hoyolab/login",
            Some(&session),
            Some(start_body()),
        )
    };
    for (status, code) in [
        (StatusCode::UNPROCESSABLE_ENTITY, "wrong_credentials"),
        (StatusCode::BAD_GATEWAY, "upstream_unknown"),
        (StatusCode::BAD_GATEWAY, "upstream_unreachable"),
    ] {
        let response = call(&app, start()).await;
        assert_eq!(response.status(), status, "{code}");
        let data = clean(response).await;
        assert_eq!(data["error"], code);
        assert_eq!(data["attempt"], Value::Null);
    }
    // Another account than the linked one: both UIDs, nothing stored.
    stoken_link(
        &app.accounts.db,
        &test_key(),
        actor.user.id,
        "42",
        "verified",
    )
    .await;
    let response = call(&app, start()).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let data = clean(response).await;
    assert_eq!(data["error"], "account_mismatch");
    assert_eq!(
        (data["hoyolab_uid"].as_str(), data["login_uid"].as_str()),
        (Some("42"), Some("77"))
    );
    // No attempt: steps are refused; cancel is idempotent.
    error(
        call(
            &app,
            request(
                "POST",
                "/api/v1/me/hoyolab/login/code",
                Some(&session),
                Some(json!({"code": "123456"})),
            ),
        )
        .await,
        StatusCode::NOT_FOUND,
        "login_not_started",
    )
    .await;
    let response = call(
        &app,
        request("DELETE", "/api/v1/me/hoyolab/login", Some(&session), None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    // A fifth start (HoYoverse answers nothing usable), then the budget is spent.
    let response = call(&app, start()).await;
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    clean(response).await;
    let response = call(&app, start()).await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    let data = clean(response).await;
    assert_eq!(data["error"], "rate_limited");
    assert!(data["retry_at"].is_string());
    // Unknown fields (and so a mistyped password field) are refused.
    let response = call(
        &app,
        request(
            "POST",
            "/api/v1/me/hoyolab/login",
            Some(&session),
            Some(json!({"account": "a", "passwd": PASSWORD})),
        ),
    )
    .await;
    assert!(response.status().is_client_error());
    // A mistyped password value is refused without being quoted back.
    let response = call(
        &app,
        request(
            "POST",
            "/api/v1/me/hoyolab/login",
            Some(&session),
            Some(json!({"account": "a", "password": 987654321})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let data = body(response).await;
    assert_eq!(data["error"], "invalid_input");
    assert!(!data.to_string().contains("987654321"));
    // Neither is a mistyped code or CAPTCHA value.
    for (path, input) in [
        ("/api/v1/me/hoyolab/login/code", json!({"code": 864213579})),
        (
            "/api/v1/me/hoyolab/login/captcha",
            json!({"version": 4, "session_id": "s", "pass_token": 864213579}),
        ),
    ] {
        let response = call(&app, request("POST", path, Some(&session), Some(input))).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path}");
        let data = body(response).await;
        assert_eq!(data["error"], "invalid_input");
        assert!(!data.to_string().contains("864213579"));
    }
}

#[tokio::test]
async fn the_login_routes_are_session_only_and_origin_bound() {
    let db = TestDatabase::new().await;
    let (accounts, actor) = db.ready_admin().await;
    let app = app_with(accounts, ScriptedLogin::default());
    let session = cookie(&app, actor.user.id).await;
    let routes = [
        ("GET", "/api/v1/me/hoyolab/login", None),
        ("POST", "/api/v1/me/hoyolab/login", Some(start_body())),
        ("DELETE", "/api/v1/me/hoyolab/login", None),
        (
            "POST",
            "/api/v1/me/hoyolab/login/captcha",
            Some(json!({"version": 3, "session_id": "s"})),
        ),
        (
            "POST",
            "/api/v1/me/hoyolab/login/captcha/refresh",
            Some(json!({})),
        ),
        ("POST", "/api/v1/me/hoyolab/login/email", Some(json!({}))),
        (
            "POST",
            "/api/v1/me/hoyolab/login/code",
            Some(json!({"code": "1"})),
        ),
        ("DELETE", "/api/v1/me/hoyolab/stoken", None),
        (
            "PUT",
            "/api/v1/me/hoyolab/stoken",
            Some(json!({"stoken": "v2_pasted", "mid": "synthetic_mid"})),
        ),
    ];
    for scope in ["read", "run"] {
        let token = token(&app, &session, scope).await;
        for (method, path, body) in routes.clone() {
            error(
                call(&app, bearer(method, path, &token, body.clone())).await,
                StatusCode::FORBIDDEN,
                "forbidden",
            )
            .await;
            // A token beside the session cookie is ambiguous.
            let mut both = request(method, path, Some(&session), body);
            both.headers_mut().insert(
                header::AUTHORIZATION,
                format!("Bearer {token}").parse().unwrap(),
            );
            error(
                call(&app, both).await,
                StatusCode::UNAUTHORIZED,
                "unauthorized",
            )
            .await;
        }
    }
    for (method, path, body) in routes {
        // No session at all.
        error(
            call(&app, request(method, path, None, body.clone())).await,
            StatusCode::UNAUTHORIZED,
            "unauthorized",
        )
        .await;
        // Changes need the dashboard's own Origin.
        if method != "GET" {
            let mut foreign = request(method, path, Some(&session), body);
            foreign
                .headers_mut()
                .insert(header::ORIGIN, "https://evil.example.test".parse().unwrap());
            error(
                call(&app, foreign).await,
                StatusCode::FORBIDDEN,
                "forbidden",
            )
            .await;
        }
    }
}

#[tokio::test]
async fn removing_the_stoken_keeps_the_cookie() {
    let db = TestDatabase::new().await;
    let (accounts, actor) = db.ready_admin().await;
    let app = app_with(accounts, ScriptedLogin::default());
    let session = cookie(&app, actor.user.id).await;
    let remove = || request("DELETE", "/api/v1/me/hoyolab/stoken", Some(&session), None);
    error(
        call(&app, remove()).await,
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    stoken_link(
        &app.accounts.db,
        &test_key(),
        actor.user.id,
        "42",
        "verified",
    )
    .await;
    let response = call(&app, remove()).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let status = body(
        call(
            &app,
            request("GET", "/api/v1/me/hoyolab", Some(&session), None),
        )
        .await,
    )
    .await;
    assert_eq!(status["status"], "verified");
    assert_eq!(status["setup_complete"], true);
    assert_eq!(status["renewal_credentials"], false);
    assert_eq!(status["renewal_rejected"], false);
    error(
        call(&app, remove()).await,
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
}

#[tokio::test]
async fn a_pasted_stoken_is_stored_without_echoing_it() {
    let db = TestDatabase::new().await;
    let (accounts, actor) = db.ready_admin().await;
    let app = app_with(accounts, ScriptedLogin::default());
    let session = cookie(&app, actor.user.id).await;
    let put = |body: Value| {
        request(
            "PUT",
            "/api/v1/me/hoyolab/stoken",
            Some(&session),
            Some(body),
        )
    };
    let pasted = json!({"stoken": "v2_synthetic-pasted-stoken", "mid": "synthetic_mid"});
    error(
        call(&app, put(pasted.clone())).await,
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    stoken_link(
        &app.accounts.db,
        &test_key(),
        actor.user.id,
        "42",
        "verified",
    )
    .await;
    let response = call(
        &app,
        request("DELETE", "/api/v1/me/hoyolab/stoken", Some(&session), None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    // A mistyped or unknown field is refused without quoting the value.
    for bad in [
        json!({"stoken": 12345678, "mid": "synthetic_mid"}),
        json!({"stoken": "v2_synthetic-pasted-stoken", "mid": "synthetic_mid", "extra": 1}),
        json!({"stoken": "synthetic-v1-stoken", "mid": "synthetic_mid"}),
    ] {
        let response = call(&app, put(bad)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let text = body(response).await.to_string();
        assert!(
            !text.contains("12345678") && !text.contains("synthetic-v1-stoken"),
            "{text}"
        );
    }
    let response = call(
        &app,
        put(json!({"stoken": "v2_synthetic-pasted-stoken", "mid": "other_mid"})),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let text = body(response).await.to_string();
    assert!(
        text.contains("conflict") && !text.contains("v2_synthetic-pasted-stoken"),
        "{text}"
    );
    let response = call(&app, put(pasted)).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let status = body(
        call(
            &app,
            request("GET", "/api/v1/me/hoyolab", Some(&session), None),
        )
        .await,
    )
    .await;
    assert_eq!(status["renewal_credentials"], true);
    assert_eq!(status["renewal_rejected"], false);
    assert_eq!(status["renewed_at"], Value::Null);
    assert_eq!(status["renewal_rejected_at"], Value::Null);
    assert!(!status.to_string().contains("synthetic-pasted-stoken"));
}
