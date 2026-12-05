use serde::de::DeserializeOwned;
use serde_json::Value;
use std::fmt;

#[cfg(any(target_arch = "wasm32", feature = "mobile", test))]
const API_PREFIX: &str = "/api/v1";
const OPENAPI_PATH: &str = "/openapi.json";
#[cfg(any(target_arch = "wasm32", feature = "mobile"))]
const JSON_LIMIT: usize = 1024 * 1024;
#[cfg(any(target_arch = "wasm32", feature = "mobile"))]
const ERROR_LIMIT: usize = 16 * 1024;

pub type Result<T> = std::result::Result<T, ApiError>;

#[derive(Clone, PartialEq, Debug)]
pub struct ApiError {
    status: Option<u16>,
    code: String,
    message_key: &'static str,
}

impl ApiError {
    pub fn is_unauthorized(&self) -> bool {
        self.status == Some(401) || self.code == "unauthorized"
    }

    /// The route or resource does not exist (also a server older than the endpoint).
    pub fn is_not_found(&self) -> bool {
        self.status == Some(404)
    }

    /// The request contradicts the server's current state (409).
    pub fn is_conflict(&self) -> bool {
        self.status == Some(409)
    }

    pub fn message_key(&self) -> &'static str {
        self.message_key
    }

    pub(crate) fn browser(message_key: &'static str) -> Self {
        Self {
            status: None,
            code: "browser_error".to_owned(),
            message_key,
        }
    }

    #[cfg(not(any(target_arch = "wasm32", feature = "mobile")))]
    fn browser_only() -> Self {
        Self::browser("messages.this_action_is_available_only_in_a_browser")
    }

    #[cfg(any(target_arch = "wasm32", feature = "mobile", test))]
    fn internal(code: &'static str, message_key: &'static str) -> Self {
        Self {
            status: None,
            code: code.to_owned(),
            message_key,
        }
    }

    #[cfg(any(target_arch = "wasm32", feature = "mobile", test))]
    fn http(status: u16, code: String) -> Self {
        // Never retain an arbitrary server string in Debug, even if Display is static.
        let code = if matches!(
            code.as_str(),
            "unauthorized"
                | "forbidden"
                | "password_change_required"
                | "initial_setup_required"
                | "not_found"
                | "conflict"
                | "rate_limited"
                | "busy"
                | "unavailable"
                | "invalid_input"
                | "upstream_error"
        ) {
            code
        } else {
            "http_error".to_owned()
        };
        let message_key = safe_message(status, &code);
        Self {
            status: Some(status),
            code,
            message_key,
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(crate::i18n::Language::English.text(self.message_key()))
    }
}

pub async fn get<T: DeserializeOwned>(path: &str) -> Result<T> {
    request_json("GET", path, None).await
}

pub async fn send(method: &str, path: &str, body: Option<Value>) -> Result<()> {
    request_unit(method, path, body).await
}

pub async fn json<T: DeserializeOwned>(method: &str, path: &str, body: Option<Value>) -> Result<T> {
    request_json(method, path, body).await
}

/// A failed request whose answer the endpoint types: `Typed` carries the parsed error body,
/// `Api` every other failure (network, session, gate, an unreadable body).
#[derive(Debug)]
#[cfg_attr(not(any(target_arch = "wasm32", feature = "mobile")), allow(dead_code))]
pub enum Refusal<E> {
    Typed(E),
    Api(ApiError),
}

/// Like `json`, but a refusal with one of `statuses` whose body parses as `E` comes back
/// typed. Session and gate refusals (401, 403) always stay `ApiError`, so the usual sign-out
/// handling applies.
/// `E` should name only the fields the screen needs: anything else in the body is dropped.
pub async fn json_or_refusal<T: DeserializeOwned, E: DeserializeOwned>(
    method: &str,
    path: &str,
    body: Option<Value>,
    statuses: &[u16],
) -> std::result::Result<T, Refusal<E>> {
    #[cfg(not(any(target_arch = "wasm32", feature = "mobile")))]
    {
        let _ = (method, path, body, statuses);
        Err(Refusal::Api(ApiError::browser_only()))
    }
    #[cfg(any(target_arch = "wasm32", feature = "mobile"))]
    {
        let url = api_path(path).map_err(Refusal::Api)?;
        let response = fetch(method, &url, body).await.map_err(Refusal::Api)?;
        let status = response.status();
        if (200..300).contains(&status) {
            return read_json(response).await.map_err(Refusal::Api);
        }
        let text = error_text(response).await;
        match typed_refusal(status, &text, statuses) {
            Some(typed) => Err(Refusal::Typed(typed)),
            None => Err(Refusal::Api(error_from_text(status, &text))),
        }
    }
}

/// The typed body of a refusal, unless it is a session or gate refusal.
#[cfg(any(target_arch = "wasm32", feature = "mobile", test))]
fn typed_refusal<E: DeserializeOwned>(status: u16, text: &str, statuses: &[u16]) -> Option<E> {
    if matches!(status, 401 | 403) || !statuses.contains(&status) {
        return None;
    }
    serde_json::from_str(text).ok()
}

pub async fn openapi() -> Result<Value> {
    request_json_at("GET", OPENAPI_PATH, None, false).await
}

async fn request_unit(method: &str, path: &str, body: Option<Value>) -> Result<()> {
    #[cfg(not(any(target_arch = "wasm32", feature = "mobile")))]
    {
        let _ = (method, path, body);
        Err(ApiError::browser_only())
    }
    #[cfg(any(target_arch = "wasm32", feature = "mobile"))]
    {
        let response = fetch(method, &api_path(path)?, body).await?;
        let status = response.status();
        if (200..300).contains(&status) {
            return Ok(());
        }
        Err(error_from_response(response).await)
    }
}

async fn request_json<T: DeserializeOwned>(
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Result<T> {
    #[cfg(not(any(target_arch = "wasm32", feature = "mobile")))]
    {
        let _ = (method, path, body);
        Err(ApiError::browser_only())
    }
    #[cfg(any(target_arch = "wasm32", feature = "mobile"))]
    {
        request_json_at(method, &api_path(path)?, body, true).await
    }
}

async fn request_json_at<T: DeserializeOwned>(
    method: &str,
    path: &str,
    body: Option<Value>,
    already_checked_path: bool,
) -> Result<T> {
    #[cfg(not(any(target_arch = "wasm32", feature = "mobile")))]
    {
        let _ = (method, path, body, already_checked_path);
        Err(ApiError::browser_only())
    }
    #[cfg(any(target_arch = "wasm32", feature = "mobile"))]
    {
        let url = if already_checked_path {
            path.to_owned()
        } else {
            public_path(path)?
        };
        let response = fetch(method, &url, body).await?;
        let status = response.status();
        if !(200..300).contains(&status) {
            return Err(error_from_response(response).await);
        }
        read_json(response).await
    }
}

#[cfg(any(target_arch = "wasm32", feature = "mobile"))]
async fn read_json<T: DeserializeOwned>(response: Response) -> Result<T> {
    let text = response.text().await.map_err(|_| {
        ApiError::internal(
            "network_error",
            "messages.the_server_response_could_not_be_read",
        )
    })?;
    if text.is_empty() {
        return Err(ApiError::internal(
            "decode_error",
            "messages.the_server_returned_no_json_data",
        ));
    }
    if text.len() > JSON_LIMIT {
        return Err(ApiError::internal(
            "response_too_large",
            "messages.the_server_response_was_too_large",
        ));
    }
    serde_json::from_str(&text).map_err(|_| {
        ApiError::internal(
            "decode_error",
            "messages.the_server_returned_unreadable_json",
        )
    })
}

#[cfg(any(target_arch = "wasm32", feature = "mobile", test))]
fn api_path(path: &str) -> Result<String> {
    checked_relative_path(path).map(|path| format!("{API_PREFIX}{path}"))
}

#[cfg(any(target_arch = "wasm32", feature = "mobile", test))]
fn public_path(path: &str) -> Result<String> {
    if path == OPENAPI_PATH {
        Ok(path.to_owned())
    } else {
        Err(ApiError::internal(
            "invalid_path",
            "messages.the_request_path_is_not_allowed",
        ))
    }
}

#[cfg(any(target_arch = "wasm32", feature = "mobile", test))]
fn checked_relative_path(path: &str) -> Result<&str> {
    if path.starts_with('/') && !path.starts_with("//") && !path.contains("://") {
        Ok(path)
    } else {
        Err(ApiError::internal(
            "invalid_path",
            "messages.the_request_path_is_not_allowed",
        ))
    }
}

#[cfg(any(target_arch = "wasm32", feature = "mobile", test))]
fn safe_message(status: u16, code: &str) -> &'static str {
    match code {
        "unauthorized" => "messages.please_sign_in_again",
        "forbidden" => "messages.you_do_not_have_access_to_this_action",
        "password_change_required" => "messages.please_change_your_password_before_continuing",
        "initial_setup_required" => "messages.initial_setup_is_required_before_continuing",
        "not_found" => "messages.the_requested_item_was_not_found",
        "conflict" => "messages.the_request_conflicts_with_current_server_state",
        "rate_limited" => "messages.too_many_attempts_please_try_again_later",
        "busy" => "messages.the_server_is_busy_please_try_again_shortly",
        "unavailable" => "messages.this_feature_is_not_available_right_now",
        "invalid_input" => "messages.please_check_the_form_and_try_again",
        "upstream_error" => "messages.the_upstream_service_could_not_be_reached_safely",
        _ if status >= 500 => "messages.the_server_could_not_complete_the_request",
        _ => "messages.the_request_could_not_be_completed",
    }
}

#[cfg(target_arch = "wasm32")]
type Response = gloo_net::http::Response;
#[cfg(feature = "mobile")]
type Response = crate::mobile::http::Response;

/// The app reaches the configured server natively; `url` is a checked absolute path.
#[cfg(feature = "mobile")]
async fn fetch(method: &str, url: &str, body: Option<Value>) -> Result<Response> {
    if !matches!(method, "GET" | "POST" | "PUT" | "PATCH" | "DELETE") {
        return Err(ApiError::internal(
            "invalid_method",
            "messages.the_request_method_is_not_allowed",
        ));
    }
    crate::mobile::http::send(method, url, body.as_ref())
        .await
        .map_err(|_| {
            ApiError::internal("network_error", "messages.the_server_could_not_be_reached")
        })
}

#[cfg(target_arch = "wasm32")]
async fn fetch(method: &str, url: &str, body: Option<Value>) -> Result<Response> {
    use gloo_net::http::Request;
    use web_sys::RequestCredentials;

    let builder = match method {
        "GET" => Request::get(url),
        "POST" => Request::post(url),
        "PUT" => Request::put(url),
        "PATCH" => Request::patch(url),
        "DELETE" => Request::delete(url),
        _ => {
            return Err(ApiError::internal(
                "invalid_method",
                "messages.the_request_method_is_not_allowed",
            ));
        }
    }
    .credentials(RequestCredentials::SameOrigin)
    .header("Accept", "application/json")
    .header("Content-Type", "application/json");

    match body {
        Some(body) => builder
            .json(&body)
            .map_err(|_| {
                ApiError::internal("encode_error", "messages.the_request_could_not_be_encoded")
            })?
            .send()
            .await
            .map_err(|_| {
                ApiError::internal("network_error", "messages.the_server_could_not_be_reached")
            }),
        None => builder.send().await.map_err(|_| {
            ApiError::internal("network_error", "messages.the_server_could_not_be_reached")
        }),
    }
}

#[cfg(any(target_arch = "wasm32", feature = "mobile"))]
async fn error_from_response(response: Response) -> ApiError {
    let status = response.status();
    let text = error_text(response).await;
    error_from_text(status, &text)
}

/// A refusal's body, dropped when it is too large to be an error object.
#[cfg(any(target_arch = "wasm32", feature = "mobile"))]
async fn error_text(response: Response) -> String {
    match response.text().await {
        Ok(text) if text.len() <= ERROR_LIMIT => text,
        Ok(_) => String::new(),
        Err(_) => String::new(),
    }
}

#[cfg(any(target_arch = "wasm32", feature = "mobile", test))]
fn error_from_text(status: u16, text: &str) -> ApiError {
    let code = serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .or_else(|| value.get("code"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| {
            match status {
                400 => "invalid_input",
                401 => "unauthorized",
                403 => "forbidden",
                404 => "not_found",
                409 => "conflict",
                429 => "rate_limited",
                503 => "unavailable",
                _ if status >= 500 => "server_error",
                _ => "request_failed",
            }
            .to_owned()
        });
    ApiError::http(status, code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_paths_are_same_origin_and_prefixed() {
        assert_eq!(api_path("/me").unwrap(), "/api/v1/me");
        assert!(api_path("https://example.test/me").is_err());
        assert!(api_path("//example.test/me").is_err());
        assert!(api_path("me").is_err());
        assert_eq!(public_path("/openapi.json").unwrap(), "/openapi.json");
        assert!(public_path("/api/v1/me").is_err());
    }

    #[test]
    fn typed_refusals_never_take_over_session_or_gate_answers() {
        #[derive(serde::Deserialize, Debug, PartialEq)]
        struct Typed {
            error: String,
        }
        let body = r#"{"error":"wrong_credentials","message":"static"}"#;
        let statuses = &[401, 403, 422, 502];
        assert_eq!(
            typed_refusal::<Typed>(422, body, statuses),
            Some(Typed {
                error: "wrong_credentials".to_owned()
            })
        );
        assert_eq!(typed_refusal::<Typed>(401, body, statuses), None);
        assert_eq!(typed_refusal::<Typed>(403, body, statuses), None);
        assert_eq!(typed_refusal::<Typed>(502, "not json", statuses), None);
        // A status the endpoint does not type keeps the usual handling.
        assert_eq!(typed_refusal::<Typed>(503, body, statuses), None);
        // An untyped answer keeps the usual static message.
        let error = error_from_text(409, r#"{"error":"conflict"}"#);
        assert_eq!(error.code, "conflict");
        assert_eq!(error_from_text(502, "").code, "http_error");
    }

    #[test]
    fn api_error_display_is_static_and_code_based() {
        let error = ApiError::http(401, "unauthorized".to_owned());
        assert!(error.is_unauthorized());
        assert_eq!(error.status, Some(401));
        assert_eq!(error.code, "unauthorized");
        assert_eq!(error.to_string(), "Please sign in again.");

        let error = ApiError::http(400, "invalid_input".to_owned());
        assert_eq!(error.to_string(), "Please check the form and try again.");
        let error = ApiError::http(500, "synthetic-secret-echo".to_owned());
        assert!(!format!("{error:?}").contains("synthetic-secret-echo"));
    }
}
