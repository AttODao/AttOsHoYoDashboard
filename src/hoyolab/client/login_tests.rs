// Synthetic answers shaped like genshin.py beff3b13 reads them; none was captured from
// HoYoverse. Expected strings were produced with Python's `json.dumps`/`hashlib.md5`.
use super::super::test_support::{ExpectedRequest, TlsMockServer};
use super::*;
use openssl::pkey::Private;
use std::collections::HashMap;

const UA: &str = "ahd-test";
const DEVICE: &str = "synthdevice0001x";
const HOST: &str = "sg-public-api.hoyoverse.com";
const LOGIN_PATH: &str = "/account/ma-passport/api/appLoginByPassword";

fn test_key() -> (Rsa<Private>, Vec<u8>) {
    let key = Rsa::generate(2048).unwrap();
    let pem = key.public_key_to_pem().unwrap();
    (key, pem)
}

fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        map.insert(
            reqwest::header::HeaderName::from_bytes(name.as_bytes()).unwrap(),
            HeaderValue::from_str(value).unwrap(),
        );
    }
    map
}

fn header_text(value: &HeaderValue) -> &str {
    value.to_str().unwrap()
}

const V3_AIGIS: &str = r#"{"session_id":"synthetic-session","mmt_type":1,"data":"{\"success\":1,\"gt\":\"synthetic-gt\",\"challenge\":\"synthetic-challenge\",\"new_captcha\":1}"}"#;
const V4_AIGIS: &str = r#"{"session_id":"synthetic-session4","mmt_type":2,"data":{"success":1,"gt":"synthetic-captcha-id","risk_type":"slide","new_captcha":true,"use_v4":true}}"#;
const VERIFY: &str = r#"{"risk_ticket":"synthetic-risk","verify_str":"{\"ticket\":\"synthetic-ticket\",\"verify_type\":\"2\"}"}"#;
const SUCCESS: &str = r#"{"retcode":0,"message":"OK","data":{"token":{"token_type":1,"token":"v2_synthetic-stoken"},"user_info":{"aid":"42","mid":"synthetic_mid","email":"s***@example.test"}}}"#;

#[test]
fn the_app_login_ds_signs_the_compact_body_like_genshin_py() {
    // hashlib.md5(b"salt=IZPgfb0dRPtBeLuFkdDznSZ6f4wWt6y2&t=1700000000&r=abc123&b={...}&q=")
    assert_eq!(
        app_login_ds(
            1_700_000_000,
            "abc123",
            r#"{"account":"QUJD","password":"REVG"}"#
        ),
        "1700000000,abc123,bb63b223ae972b8d18c4aa2c6435b2cf"
    );
}

#[test]
fn credentials_are_rsa_encrypted_to_the_given_key_and_never_shown() {
    let (key, pem) = test_key();
    let first =
        EncryptedLogin::encrypt_with(&pem, "someone@example.test", "synthetic-password").unwrap();
    let decrypt = |text: &str| {
        let bytes = STANDARD.decode(text).unwrap();
        assert_eq!(bytes.len(), 256);
        let mut out = vec![0; 256];
        let len = key
            .private_decrypt(&bytes, &mut out, Padding::PKCS1)
            .unwrap();
        String::from_utf8(out[..len].to_vec()).unwrap()
    };
    assert_eq!(decrypt(&first.account), "someone@example.test");
    assert_eq!(decrypt(&first.password), "synthetic-password");
    // PKCS#1 v1.5 padding is random: the same input encrypts differently.
    let second =
        EncryptedLogin::encrypt_with(&pem, "someone@example.test", "synthetic-password").unwrap();
    assert_ne!(first.password, second.password);
    assert_eq!(format!("{first:?}"), "EncryptedLogin { .. }");
    let (body, signed) = first.bodies();
    assert_eq!(
        *body,
        format!(
            r#"{{"account": "{}", "password": "{}"}}"#,
            first.account, first.password
        )
    );
    assert_eq!(
        *signed,
        format!(
            r#"{{"account":"{}","password":"{}"}}"#,
            first.account, first.password
        )
    );
    for (account, password) in [("", "p"), ("a", ""), ("a", &"p".repeat(246) as &str)] {
        let error = EncryptedLogin::encrypt_with(&pem, account, password).unwrap_err();
        assert!(!format!("{error:?} {error}").contains("pppp"));
    }
    // genshin.py's production key is a 2048-bit RSA public key.
    let production = Rsa::public_key_from_pem(LOGIN_KEY).unwrap();
    assert_eq!(production.size(), 256);
    assert!(EncryptedLogin::encrypt("someone@example.test", "synthetic-password").is_ok());
}

#[test]
fn headers_and_bodies_match_python_json_dumps() {
    let v3 = CaptchaResult::V3 {
        session_id: "sess".into(),
        geetest_challenge: "c1".into(),
        geetest_validate: "v1".into(),
        geetest_seccode: "v1|jordan".into(),
    };
    let header = v3.aigis_header().unwrap();
    assert!(header.is_sensitive());
    let (session, data) = header_text(&header).split_once(';').unwrap();
    assert_eq!(session, "sess");
    assert_eq!(
        String::from_utf8(STANDARD.decode(data).unwrap()).unwrap(),
        r#"{"geetest_challenge": "c1", "geetest_validate": "v1", "geetest_seccode": "v1|jordan"}"#
    );
    let v4 = CaptchaResult::V4 {
        session_id: "s4".into(),
        captcha_id: "cid".into(),
        lot_number: "lot".into(),
        pass_token: "pt".into(),
        gen_time: "123".into(),
        captcha_output: "out/+=".into(),
    };
    let header = v4.aigis_header().unwrap();
    let (session, data) = header_text(&header).split_once(';').unwrap();
    assert_eq!(session, "s4");
    assert_eq!(
        String::from_utf8(STANDARD.decode(data).unwrap()).unwrap(),
        r#"{"captcha_id": "cid", "lot_number": "lot", "pass_token": "pt", "gen_time": "123", "captcha_output": "out/+="}"#
    );
    assert_eq!(format!("{v4:?}"), "CaptchaResult { .. }");
    let ticket = ActionTicket::new("risk", "tick", "2");
    assert_eq!(
        header_text(&ticket.verify_header().unwrap()),
        r#"{"risk_ticket": "risk", "verify_str": "{\"ticket\": \"tick\", \"verify_type\": \"2\"}"}"#
    );
    assert_eq!(format!("{ticket:?}"), "ActionTicket { .. }");
    // Browser input outside printable ASCII is refused (Python would escape it otherwise).
    for bad in ["", "\u{e9}", "a\nb", "a\tb"] {
        let result = CaptchaResult::V3 {
            session_id: "sess".into(),
            geetest_challenge: bad.into(),
            geetest_validate: "v".into(),
            geetest_seccode: "s".into(),
        };
        if bad.is_empty() {
            assert!(result.aigis_header().is_ok());
        } else {
            assert!(result.aigis_header().is_err(), "{bad:?}");
        }
    }
    let bad_session = CaptchaResult::V3 {
        session_id: "a;b".into(),
        geetest_challenge: "c".into(),
        geetest_validate: "v".into(),
        geetest_seccode: "s".into(),
    };
    assert!(bad_session.aigis_header().is_err());
}

#[test]
fn login_answers_are_classified_without_echoing_values() {
    let none = HeaderMap::new();
    assert_eq!(
        decode_login(&none, SUCCESS.as_bytes()),
        Ok(LoginAnswer::LoggedIn(LoginTokens {
            stoken: "v2_synthetic-stoken".into(),
            aid: "42".into(),
            mid: "synthetic_mid".into(),
        }))
    );
    let numeric = SUCCESS.replace(r#""aid":"42""#, r#""aid":42"#);
    assert!(matches!(
        decode_login(&none, numeric.as_bytes()),
        Ok(LoginAnswer::LoggedIn(LoginTokens { aid, .. })) if aid == "42"
    ));
    let captcha = br#"{"retcode":-3101,"message":"synthetic-message","data":null}"#;
    assert_eq!(
        decode_login(&headers(&[("x-rpc-aigis", V3_AIGIS)]), captcha),
        Ok(LoginAnswer::Captcha(Captcha::V3 {
            session_id: "synthetic-session".into(),
            gt: "synthetic-gt".into(),
            challenge: "synthetic-challenge".into(),
            new_captcha: 1,
            success: 1,
        }))
    );
    assert_eq!(
        decode_login(&headers(&[("x-rpc-aigis", V4_AIGIS)]), captcha),
        Ok(LoginAnswer::Captcha(Captcha::V4 {
            session_id: "synthetic-session4".into(),
            captcha_id: "synthetic-captcha-id".into(),
            risk_type: "slide".into(),
            new_captcha: 1,
            success: 1,
        }))
    );
    let email = br#"{"retcode":-3239,"message":"synthetic-message","data":null}"#;
    assert_eq!(
        decode_login(&headers(&[("x-rpc-verify", VERIFY)]), email),
        Ok(LoginAnswer::Email(ActionTicket::new(
            "synthetic-risk",
            "synthetic-ticket",
            "2"
        )))
    );
    let object = r#"{"risk_ticket":"synthetic-risk","verify_str":{"ticket":"synthetic-ticket","verify_type":"2"}}"#;
    assert!(matches!(
        decode_login(&headers(&[("x-rpc-verify", object)]), email),
        Ok(LoginAnswer::Email(_))
    ));
    // A challenge answer without (or with a broken) challenge header.
    for (map, body) in [
        (HeaderMap::new(), captcha.as_slice()),
        (
            headers(&[("x-rpc-aigis", "{\"session_id\":\"s\"}")]),
            captcha,
        ),
        (headers(&[("x-rpc-aigis", "not json")]), captcha),
        (HeaderMap::new(), email.as_slice()),
        (
            headers(&[("x-rpc-verify", "{\"risk_ticket\":\"r\"}")]),
            email,
        ),
    ] {
        let error = decode_login(&map, body).unwrap_err();
        assert!(matches!(error, Error::InvalidData(_)), "{error:?}");
    }
    // Every other answer keeps only its number.
    for retcode in [-3208, -3004, -3203, -3202, -3102, -3206, -1] {
        let body = format!(r#"{{"retcode":{retcode},"message":"synthetic-message","data":null}}"#);
        let error = decode_login(&none, body.as_bytes()).unwrap_err();
        assert_eq!(error, Error::Upstream { code: retcode });
        assert!(!format!("{error:?} {error}").contains("synthetic"));
    }
    // Malformed success data never echoes the token.
    for body in [
        r#"{"retcode":0,"data":null}"#,
        r#"{"retcode":0,"data":{"token":{"token":"v2_synthetic-stoken"},"user_info":{"aid":"4a","mid":"m"}}}"#,
        r#"{"retcode":0,"data":{"token":{"token":"v2_synthetic;stoken"},"user_info":{"aid":"42","mid":"m"}}}"#,
        r#"{"retcode":0,"data":{"token":{"token":"v2_synthetic-stoken"}}}"#,
    ] {
        let error = decode_login(&none, body.as_bytes()).unwrap_err();
        assert!(
            !format!("{error:?} {error}").contains("synthetic"),
            "{body}"
        );
    }
    assert_eq!(decode_login(&none, b"<html>"), Err(Error::InvalidEnvelope));
    assert_eq!(
        format!(
            "{:?}",
            LoginTokens {
                stoken: "v2_synthetic".into(),
                aid: "1".into(),
                mid: "m".into()
            }
        ),
        "LoginTokens { .. }"
    );
}

/// The login request as genshin.py sends it: JSON body with spaces, DS over the compact
/// form, `APP_LOGIN_HEADERS` and the device id.
fn login_request(
    headers: &HashMap<String, String>,
    body: &[u8],
) -> std::result::Result<(), String> {
    let body = std::str::from_utf8(body).map_err(|_| "body is not UTF-8")?;
    let value: Value = serde_json::from_str(body).map_err(|_| "body is not JSON")?;
    let (account, password) = (
        value["account"].as_str().ok_or("no account")?,
        value["password"].as_str().ok_or("no password")?,
    );
    if body != format!(r#"{{"account": "{account}", "password": "{password}"}}"#) {
        return Err(format!("body shape: {body}"));
    }
    if STANDARD
        .decode(account)
        .map_err(|_| "account not base64")?
        .len()
        != 256
        || STANDARD
            .decode(password)
            .map_err(|_| "password not base64")?
            .len()
            != 256
    {
        return Err("credentials are not 2048-bit RSA blocks".into());
    }
    let ds = headers.get("ds").ok_or("no ds")?;
    let mut parts = ds.split(',');
    let (t, r) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let signed = format!(r#"{{"account":"{account}","password":"{password}"}}"#);
    if r.len() != 6 || !r.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(format!("ds nonce: {ds}"));
    }
    if *ds != app_login_ds(t.parse().map_err(|_| "ds time")?, r, &signed) {
        return Err(format!("ds does not sign the compact body: {ds}"));
    }
    if headers.contains_key("cookie") {
        return Err("the login sends no Cookie".into());
    }
    Ok(())
}

fn login(response: &str) -> ExpectedRequest {
    ExpectedRequest::post(HOST, LOGIN_PATH, response.to_owned())
        .header("x-rpc-app_id", "c9oqaq3s3gu8")
        .header("x-rpc-client_type", "2")
        .header("x-rpc-aigis_v4", "true")
        .header("x-rpc-app_version", "4.8.0")
        .header("x-rpc-sdk_version", "2.2.0")
        .header("x-rpc-device_id", DEVICE)
        .header("content-type", "application/json")
        .header("user-agent", UA)
        .check(login_request)
}

#[tokio::test]
async fn the_captcha_and_email_branches_run_over_local_tls() {
    let aigis = r#"sess;eyJnZWV0ZXN0X2NoYWxsZW5nZSI6ICJjMSIsICJnZWV0ZXN0X3ZhbGlkYXRlIjogInYxIiwgImdlZXRlc3Rfc2VjY29kZSI6ICJ2MXxqb3JkYW4ifQ=="#;
    let verify = r#"{"risk_ticket": "synthetic-risk", "verify_str": "{\"ticket\": \"synthetic-ticket\", \"verify_type\": \"2\"}"}"#;
    let server = TlsMockServer::start(vec![
        login(r#"{"retcode":-3101,"message":"synthetic","data":null}"#)
            .response_header("x-rpc-aigis", V3_AIGIS)
            .absent_header("x-rpc-aigis")
            .absent_header("x-rpc-verify"),
        login(r#"{"retcode":-3239,"message":"synthetic","data":null}"#)
            .header("x-rpc-aigis", aigis)
            .absent_header("x-rpc-verify")
            .response_header("x-rpc-verify", VERIFY),
        ExpectedRequest::post(
            HOST,
            "/account/ma-verifier/api/createEmailCaptchaByActionTicket",
            r#"{"retcode":-3101,"message":"synthetic","data":null}"#.to_owned(),
        )
        .header("x-rpc-app_id", "c9oqaq3s3gu8")
        .header("x-rpc-client_type", "2")
        .absent_header("x-rpc-aigis")
        .absent_header("x-rpc-device_id")
        .response_header("x-rpc-aigis", V4_AIGIS)
        .request_body(r#"{"action_type": "verify_for_component", "action_ticket": "synthetic-ticket"}"#),
        ExpectedRequest::post(
            HOST,
            "/account/ma-verifier/api/createEmailCaptchaByActionTicket",
            r#"{"retcode":0,"message":"OK","data":null}"#.to_owned(),
        )
        .present_header("x-rpc-aigis")
        .request_body(r#"{"action_type": "verify_for_component", "action_ticket": "synthetic-ticket"}"#),
        ExpectedRequest::post(
            HOST,
            "/account/ma-verifier/api/verifyActionTicketPartly",
            r#"{"retcode":-3205,"message":"synthetic","data":null}"#.to_owned(),
        )
        .header("x-rpc-app_id", "c9oqaq3s3gu8")
        .header("x-rpc-client_type", "2")
        .request_body(r#"{"action_type": "verify_for_component", "action_ticket": "synthetic-ticket", "email_captcha": "000000", "verify_method": 2}"#),
        ExpectedRequest::post(
            HOST,
            "/account/ma-verifier/api/verifyActionTicketPartly",
            r#"{"retcode":0,"message":"OK","data":null}"#.to_owned(),
        )
        .request_body(r#"{"action_type": "verify_for_component", "action_ticket": "synthetic-ticket", "email_captcha": "123456", "verify_method": 2}"#),
        login(SUCCESS)
            .header("x-rpc-verify", verify)
            .absent_header("x-rpc-aigis"),
    ]);
    let client = LoginClient::with_http(server.client(UA));
    let credentials =
        EncryptedLogin::encrypt("someone@example.test", "synthetic-password").unwrap();
    let Ok(LoginAnswer::Captcha(captcha)) = client.login(DEVICE, &credentials, None).await else {
        panic!("captcha expected");
    };
    assert_eq!(captcha.session_id(), "synthetic-session");
    let solved = LoginProof::Captcha(CaptchaResult::V3 {
        session_id: "sess".into(),
        geetest_challenge: "c1".into(),
        geetest_validate: "v1".into(),
        geetest_seccode: "v1|jordan".into(),
    });
    let Ok(LoginAnswer::Email(ticket)) = client.login(DEVICE, &credentials, Some(&solved)).await
    else {
        panic!("email verification expected");
    };
    let Ok(EmailAnswer::Captcha(Captcha::V4 { .. })) = client.send_email(&ticket, None).await
    else {
        panic!("captcha for the email expected");
    };
    let solved_v4 = CaptchaResult::V4 {
        session_id: "synthetic-session4".into(),
        captcha_id: "synthetic-captcha-id".into(),
        lot_number: "lot".into(),
        pass_token: "pt".into(),
        gen_time: "1".into(),
        captcha_output: "out".into(),
    };
    assert_eq!(
        client.send_email(&ticket, Some(&solved_v4)).await,
        Ok(EmailAnswer::Sent)
    );
    assert_eq!(
        client.verify_email(&ticket, "000000").await,
        Err(Error::Upstream { code: -3205 })
    );
    assert_eq!(client.verify_email(&ticket, "123456").await, Ok(()));
    let answer = client
        .login(
            DEVICE,
            &credentials,
            Some(&LoginProof::Ticket(ticket.clone())),
        )
        .await;
    assert!(
        matches!(answer, Ok(LoginAnswer::LoggedIn(LoginTokens { ref aid, .. })) if aid == "42")
    );
    server.assert_finished();
    // A malformed code never leaves AHD.
    for code in ["", "12 34", "1234567890abcdefg", "12\"3"] {
        assert!(
            client.prepare_verify_email(&ticket, code).is_err(),
            "{code:?}"
        );
    }
}

#[test]
fn the_device_id_and_requests_are_checked_before_sending() {
    let client = LoginClient::with_http(Client::new());
    let credentials =
        EncryptedLogin::encrypt("someone@example.test", "synthetic-password").unwrap();
    for device in ["", "a b", "x\r\ny", &"a".repeat(65) as &str] {
        assert!(
            client
                .prepare_login(device, &credentials, None, &(1, "abcdef".into()))
                .is_err(),
            "{device:?}"
        );
    }
    let request = client
        .prepare_login(
            DEVICE,
            &credentials,
            Some(&LoginProof::Ticket(ActionTicket::new("r", "t", "2"))),
            &(1, "abcdef".into()),
        )
        .unwrap()
        .build()
        .unwrap();
    assert!(request.headers()["x-rpc-verify"].is_sensitive());
    assert_eq!(request.headers()["x-rpc-device_id"], DEVICE);
    assert_eq!(request.url().as_str(), LOGIN_URL);
    assert!(!format!("{:?}", request.headers()).contains("risk_ticket"));
}
