// Synthetic answers shaped like genshin.py and hoyolab-auto read them; none was captured
// from HoYoverse.
use super::super::test_support::{ExpectedRequest, TlsMockServer};
use super::*;

const STOKEN: &str = "v2_synthetic-stoken";
const MID: &str = "synthetic_mid";
const UA: &str = "ahd-test";

fn credentials() -> RenewalCredentials<'static> {
    RenewalCredentials {
        stoken: STOKEN,
        mid: MID,
        account_id: "42",
    }
}

fn tokens(list: &str) -> String {
    format!(
        r#"{{"retcode":0,"message":"OK","data":{{"tokens":{list},"user_info":{{"aid":"42"}}}}}}"#
    )
}

#[test]
fn the_app_login_ds_uses_genshin_py_s_salt() {
    // md5("salt=IZPgfb0dRPtBeLuFkdDznSZ6f4wWt6y2&t=1700000000&r=abcdef"), computed apart.
    assert_eq!(
        app_login_ds(1_700_000_000, "abcdef"),
        "1700000000,abcdef,cf3c708b9ef327787e406c0e7b30277c"
    );
}

#[test]
fn answers_yield_both_tokens_or_an_error_without_values() {
    let both = tokens(
        r#"[{"token_type":4,"token":"synthetic-cookie-token"},{"token_type":2,"token":"v2_synthetic-ltoken"},{"token_type":9,"token":"other"}]"#,
    );
    assert_eq!(
        decode(both.as_bytes()),
        Ok(RenewedTokens {
            ltoken_v2: "v2_synthetic-ltoken".into(),
            cookie_token_v2: "synthetic-cookie-token".into(),
        })
    );
    // A missing or empty type is a failed renewal, never half of one.
    for list in [
        r#"[{"token_type":2,"token":"v2_synthetic-ltoken"}]"#,
        r#"[{"token_type":4,"token":"synthetic-cookie-token"}]"#,
        r#"[{"token_type":2,"token":""},{"token_type":4,"token":"synthetic-cookie-token"}]"#,
        r#"[]"#,
    ] {
        let error = decode(tokens(list).as_bytes()).unwrap_err();
        assert!(matches!(error, Error::InvalidData(_)), "{list}");
        assert!(
            !format!("{error:?} {error}").contains("synthetic"),
            "{list}"
        );
    }
    assert_eq!(
        decode(br#"{"retcode":0,"data":null}"#),
        Err(Error::MissingData)
    );
    let error = decode(br#"{"retcode":0,"data":{"tokens":"synthetic-cookie-token"}}"#).unwrap_err();
    assert!(!format!("{error:?} {error}").contains("synthetic"));
    // Error answers keep only the number; the message is dropped.
    for retcode in [-100, 10001, -1071, -3101, -1] {
        let body = format!(
            r#"{{"retcode":{retcode},"message":"synthetic-message-with-secret","data":null}}"#
        );
        let error = decode(body.as_bytes()).unwrap_err();
        assert_eq!(error, Error::Upstream { code: retcode });
        assert!(!format!("{error:?} {error}").contains("synthetic"));
        assert_eq!(
            stoken_rejected(&error),
            [-100, 10001, -1071].contains(&retcode),
            "{retcode}"
        );
    }
    // Anything that is not the envelope.
    for body in [
        b"<html>blocked</html>".as_slice(),
        br#"{"data":{}}"#,
        br#"{"retcode":"0"}"#,
        b"",
    ] {
        assert_eq!(decode(body), Err(Error::InvalidEnvelope));
    }
    assert!(!stoken_rejected(&Error::Network));
    assert!(!stoken_rejected(&Error::Http(401)));
}

#[tokio::test]
async fn the_request_matches_genshin_py_over_local_tls() {
    let cookie = "stoken=v2_synthetic-stoken; mid=synthetic_mid; ltuid_v2=42; \
                  ltmid_v2=synthetic_mid; account_id_v2=42; account_mid_v2=synthetic_mid";
    let server = TlsMockServer::start(vec![
        ExpectedRequest::post(
            "sg-public-api.hoyoverse.com",
            "/account/ma-passport/token/getBySToken",
            tokens(r#"[{"token_type":2,"token":"v2_new-ltoken"},{"token_type":4,"token":"new-cookie-token"}]"#),
        )
        .header("cookie", cookie)
        .header("x-rpc-app_id", "c9oqaq3s3gu8")
        .header("content-type", "application/json")
        .header("user-agent", UA)
        .present_header("ds")
        .absent_header("x-rpc-signgame")
        .request_body(r#"{"dst_token_types":[2,4]}"#),
        ExpectedRequest::post(
            "sg-public-api.hoyoverse.com",
            "/account/ma-passport/token/getBySToken",
            r#"{"retcode":-100,"message":"synthetic-message","data":null}"#.to_owned(),
        )
        .request_body(r#"{"dst_token_types":[2,4]}"#),
    ]);
    let client = TokenRenewalClient::with_http(server.client(UA), credentials()).unwrap();
    assert_eq!(
        client.renew().await,
        Ok(RenewedTokens {
            ltoken_v2: "v2_new-ltoken".into(),
            cookie_token_v2: "new-cookie-token".into(),
        })
    );
    assert_eq!(client.renew().await, Err(Error::Upstream { code: -100 }));
    server.assert_finished();
}

#[test]
fn the_cookie_is_sensitive_checked_and_never_in_diagnostics() {
    let client = TokenRenewalClient::with_http(Client::new(), credentials()).unwrap();
    let request = client.prepare("1,abcdef,0").build().unwrap();
    assert!(request.headers()["cookie"].is_sensitive());
    assert!(!format!("{:?}", request.headers()).contains("synthetic-stoken"));
    assert_eq!(request.method(), Method::POST);
    assert_eq!(request.url().as_str(), RENEWAL_URL);
    for (stoken, mid, account_id) in [
        ("", MID, "42"),
        (STOKEN, "", "42"),
        (STOKEN, MID, ""),
        (STOKEN, MID, "4a"),
        ("v2_a;b", MID, "42"),
        (STOKEN, "mid\r\nInjected: 1", "42"),
    ] {
        let result = TokenRenewalClient::with_http(
            Client::new(),
            RenewalCredentials {
                stoken,
                mid,
                account_id,
            },
        );
        match result {
            Ok(_) => panic!("{stoken:?} {mid:?} {account_id:?} accepted"),
            Err(error) => assert!(!format!("{error:?} {error}").contains("synthetic")),
        }
    }
    assert_eq!(
        format!(
            "{:?}",
            RenewedTokens {
                ltoken_v2: "synthetic-ltoken".into(),
                cookie_token_v2: "synthetic-cookie-token".into(),
            }
        ),
        "RenewedTokens { .. }"
    );
}
