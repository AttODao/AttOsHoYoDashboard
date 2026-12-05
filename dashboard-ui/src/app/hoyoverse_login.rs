//! AHD's own HoYoverse login (Settings › HoYoLAB link): the answers of
//! `/me/hoyolab/login*`, the steps the screen walks through, and the requests. The server
//! keeps the attempt (and the encrypted password) and stays the authority on every rule;
//! this only decides which step and which problem the screen shows. The password never
//! lives here: the caller hands it over once for the start request.
use super::actions::handle_api_error_for;
use super::state::{AppState, generation_matches};
use crate::api::{self, Refusal};
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A Geetest check HoYoverse asked for (`GeetestChallenge`); passed to the widget as is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Challenge {
    pub(crate) version: u8,
    pub(crate) session_id: String,
    #[serde(default)]
    pub(crate) gt: Option<String>,
    #[serde(default)]
    pub(crate) challenge: Option<String>,
    #[serde(default)]
    pub(crate) new_captcha: Option<bool>,
    #[serde(default)]
    pub(crate) captcha_id: Option<String>,
    #[serde(default)]
    pub(crate) risk_type: Option<String>,
    #[serde(default)]
    pub(crate) user_info: Option<String>,
    pub(crate) api_server: String,
}

/// A login waiting for the owner (`HoyoverseLoginAttempt`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct Attempt {
    /// `none`, `captcha_required`, `email_code_required` or `busy`.
    pub(crate) state: String,
    #[serde(default)]
    pub(crate) email_hint: Option<String>,
    #[serde(default)]
    pub(crate) captcha: Option<Challenge>,
    #[serde(default)]
    pub(crate) resend_available_at: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
enum LinkedTag {
    #[serde(rename = "linked")]
    Linked,
}

/// The finished login (`HoyoverseLinked`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Linked {
    #[allow(dead_code)]
    state: LinkedTag,
    hoyolab_uid: String,
    newly_linked: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
enum Answer {
    Linked(Linked),
    Attempt(Box<Attempt>),
}

/// A typed refusal (`HoyoverseLoginError`); its static `message` is never read.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(crate) struct LoginRefusal {
    error: String,
    #[serde(default)]
    attempt: Option<Attempt>,
    #[serde(default)]
    retry_at: Option<String>,
    #[serde(default)]
    hoyolab_uid: Option<String>,
    #[serde(default)]
    login_uid: Option<String>,
}

/// Where the login stands on screen.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    /// No login on screen: the renewal section shows its buttons.
    Idle,
    /// Email address and password.
    Account,
    /// The Geetest check; None until a new one is loaded (after a failed one).
    Captcha(Option<Challenge>),
    /// The emailed verification code.
    Email {
        email_hint: Option<String>,
        resend_available_at: Option<String>,
    },
    /// Stored: the stoken (and, for a new link, the Cookie) is saved.
    Done { newly_linked: bool, uid: String },
    /// The login cannot go on; only starting over helps.
    Stopped(Stop),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Stop {
    /// Another account than the linked HoYoLAB UID.
    Mismatch { got: String, linked: String },
    /// An answer AHD did not expect.
    Unknown,
}

/// What went wrong in the current step, shown with it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Problem {
    /// Under the password field.
    Password,
    /// Above the step; the time is known only when the server says it.
    RateLimited(Option<String>),
    Unreachable,
    /// The attempt is gone (its 10 minutes passed, or the server restarted).
    Expired,
    CaptchaFailed,
    /// The widget reported an error after it was shown (usually an expired check).
    CaptchaExpired,
    /// The widget could not be loaded from Geetest.
    CaptchaLoad,
    /// Under the code field.
    CodeWrong,
}

/// One step of the progress list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Done,
    Current,
    Upcoming,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Flow {
    pub(crate) step: Step,
    pub(crate) problem: Option<Problem>,
    /// A request to HoYoverse (through AHD) is on its way.
    pub(crate) sending: bool,
    captcha_seen: bool,
    email_seen: bool,
    /// Which login this is: answers of a cancelled or restarted one are dropped.
    run: u64,
    /// Counts the checks shown in this login: each answer that asks for a check starts a
    /// new widget, even when the challenge looks the same (a v4 check keeps its ids).
    pub(crate) captcha_round: u64,
    /// The shown check's result was sent: Geetest does not take it twice, so a refusal
    /// that brings no new check leaves the step without a widget (load a new one).
    captcha_spent: bool,
}

impl Default for Flow {
    fn default() -> Self {
        Self {
            step: Step::Idle,
            problem: None,
            sending: false,
            captcha_seen: false,
            email_seen: false,
            run: 0,
            captcha_round: 0,
            captcha_spent: false,
        }
    }
}

impl Flow {
    /// The empty sign-in form.
    pub(crate) fn start() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            step: Step::Account,
            run: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            ..Self::default()
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.step != Step::Idle
    }

    /// The progress list: sign-in and done, with the check and the email code only once
    /// HoYoverse asked for them. None for a stopped login.
    pub(crate) fn marks(&self) -> Option<Vec<(&'static str, Mark)>> {
        let current = match &self.step {
            Step::Idle | Step::Stopped(_) => return None,
            Step::Account => "hoyoverse.step_account",
            Step::Captcha(_) => "hoyoverse.step_captcha",
            Step::Email { .. } => "hoyoverse.step_email",
            Step::Done { .. } => "hoyoverse.step_done",
        };
        let mut keys = vec!["hoyoverse.step_account"];
        if self.captcha_seen {
            keys.push("hoyoverse.step_captcha");
        }
        if self.email_seen {
            keys.push("hoyoverse.step_email");
        }
        keys.push("hoyoverse.step_done");
        let at = keys.iter().position(|key| *key == current).unwrap_or(0);
        Some(
            keys.into_iter()
                .enumerate()
                .map(|(index, key)| {
                    let mark = match index.cmp(&at) {
                        std::cmp::Ordering::Less => Mark::Done,
                        std::cmp::Ordering::Equal => Mark::Current,
                        std::cmp::Ordering::Greater => Mark::Upcoming,
                    };
                    (key, mark)
                })
                .collect(),
        )
    }

    /// Whether the optional-steps note belongs under the progress list.
    pub(crate) fn optional_note(&self) -> bool {
        self.step == Step::Account && !self.captcha_seen && !self.email_seen
    }

    /// A waiting attempt becomes its step; `none` means the attempt is gone.
    fn waiting(&mut self, attempt: Attempt) {
        match attempt.state.as_str() {
            "captcha_required" => {
                self.captcha_seen = true;
                self.captcha_round += 1;
                self.captcha_spent = false;
                self.step = Step::Captcha(attempt.captcha);
            }
            "email_code_required" => {
                self.email_seen = true;
                self.step = Step::Email {
                    email_hint: attempt.email_hint,
                    resend_available_at: attempt.resend_available_at,
                };
            }
            // Another request of this login is running: stay where the screen is.
            "busy" => {}
            _ => {
                self.step = Step::Account;
                self.problem = Some(Problem::Expired);
            }
        }
    }

    /// The widget's result is on its way to the server.
    pub(crate) fn captcha_sent(&mut self) {
        self.sending = true;
        self.captcha_spent = true;
    }

    fn answered(&mut self, answer: Answer) {
        self.sending = false;
        self.problem = None;
        self.captcha_spent = false;
        match answer {
            Answer::Linked(linked) => {
                self.step = Step::Done {
                    newly_linked: linked.newly_linked,
                    uid: linked.hoyolab_uid,
                };
            }
            Answer::Attempt(attempt) => self.waiting(*attempt),
        }
    }

    /// Applies a refusal. True when the screen should read the attempt again (another
    /// step or request of the same login was in the way).
    fn refused(&mut self, refusal: LoginRefusal) -> bool {
        self.sending = false;
        self.problem = None;
        let LoginRefusal {
            error,
            attempt,
            retry_at,
            hoyolab_uid,
            login_uid,
        } = refusal;
        let spent = std::mem::take(&mut self.captcha_spent);
        let came_with_attempt = attempt.is_some();
        // Without the attempt in the answer (a general limit), the step stays as it is.
        let resume = |flow: &mut Self, attempt: Option<Attempt>| {
            if let Some(attempt) = attempt {
                flow.waiting(attempt);
            }
        };
        match error.as_str() {
            "wrong_credentials" => {
                self.step = Step::Account;
                self.problem = Some(Problem::Password);
            }
            "rate_limited" => {
                resume(self, attempt);
                self.problem = Some(Problem::RateLimited(retry_at));
            }
            "upstream_unreachable" => {
                resume(self, attempt);
                self.problem = Some(Problem::Unreachable);
            }
            "captcha_failed" => {
                self.captcha_seen = true;
                self.captcha_round += 1;
                self.step = Step::Captcha(attempt.and_then(|attempt| attempt.captcha));
                self.problem = Some(Problem::CaptchaFailed);
            }
            "code_wrong" => {
                resume(self, attempt);
                self.problem = Some(Problem::CodeWrong);
            }
            "login_not_started" => {
                self.step = Step::Account;
                self.problem = Some(Problem::Expired);
            }
            "account_mismatch" => {
                self.step = Step::Stopped(Stop::Mismatch {
                    got: login_uid.unwrap_or_default(),
                    linked: hoyolab_uid.unwrap_or_default(),
                });
            }
            "wrong_step" | "login_busy" => match attempt {
                Some(attempt) => self.waiting(attempt),
                None => {
                    // Decided once the attempt is read again.
                    self.captcha_spent = spent;
                    return true;
                }
            },
            _ => self.step = Step::Stopped(Stop::Unknown),
        }
        if spent && !came_with_attempt {
            self.drop_spent_check();
        }
        false
    }

    /// A request failed without a typed answer (the usual error handling shows it).
    fn request_failed(&mut self) {
        self.sending = false;
        if std::mem::take(&mut self.captcha_spent) {
            self.drop_spent_check();
        }
    }

    /// The sent result cannot be used again: offer a new check instead of the shown one.
    fn drop_spent_check(&mut self) {
        if matches!(self.step, Step::Captcha(Some(_))) {
            self.captcha_round += 1;
            self.step = Step::Captcha(None);
        }
    }

    /// Applies the attempt read again after a reload, a return to the tab or another
    /// request in the way. True while another request of the login still runs (`busy`):
    /// the screen stays where it is and reads again shortly.
    fn resumed(&mut self, attempt: Attempt) -> bool {
        match attempt.state.as_str() {
            "captcha_required" | "email_code_required" => {
                if !self.active() {
                    // Picked up after a reload or a return to the tab: a login of its own.
                    *self = Flow::start();
                }
                self.problem = None;
                self.waiting(attempt);
                false
            }
            "busy" => true,
            _ => {
                if self.active() && !matches!(self.step, Step::Done { .. } | Step::Stopped(_)) {
                    self.step = Step::Account;
                }
                false
            }
        }
    }

    /// The widget's own trouble with the check.
    pub(crate) fn widget_problem(&mut self, problem: Problem) {
        if matches!(self.step, Step::Captcha(_)) {
            self.problem = Some(problem);
        }
    }
}

/// The CAPTCHA result for `challenge`: the widget's `getValidate()` fields with the
/// version and session.
pub(crate) fn captcha_body(
    challenge: &Challenge,
    result: &serde_json::Map<String, Value>,
) -> Value {
    let names: &[&str] = if challenge.version == 3 {
        &["geetest_challenge", "geetest_validate", "geetest_seccode"]
    } else {
        &[
            "captcha_id",
            "lot_number",
            "pass_token",
            "gen_time",
            "captcha_output",
        ]
    };
    let mut body = serde_json::Map::new();
    body.insert("version".into(), json!(challenge.version));
    body.insert("session_id".into(), json!(challenge.session_id));
    for name in names {
        if let Some(value) = result.get(*name).filter(|value| value.is_string()) {
            body.insert((*name).into(), value.clone());
        }
    }
    Value::Object(body)
}

/// A verification code as typed: spaces dropped, letters and digits only (HoYoverse sends
/// digits; the server allows up to 16 letters or digits).
pub(crate) fn clean_code(raw: &str) -> Option<String> {
    let code: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    (!code.is_empty() && code.len() <= 16 && code.chars().all(|c| c.is_ascii_alphanumeric()))
        .then_some(code)
}

/// The statuses of `HoyoverseLoginError`; other refusals (a 503, a session problem) take the
/// usual error handling.
const LOGIN_REFUSALS: &[u16] = &[400, 404, 409, 422, 429, 502];

/// Sends one login request and applies its answer, unless the session changed meanwhile.
/// Never holds `state.busy`: HoYoverse can take seconds, and the shell stays usable.
pub(crate) async fn exchange(
    state: Signal<AppState>,
    flow: Signal<Flow>,
    generation: u64,
    method: &'static str,
    path: &'static str,
    body: Option<Value>,
) {
    let Some(run) = run_of(flow) else {
        return;
    };
    edit(flow, |flow| flow.sending = true);
    let result =
        api::json_or_refusal::<Answer, LoginRefusal>(method, path, body, LOGIN_REFUSALS).await;
    if !generation_matches(state, generation) {
        return;
    }
    if run_of(flow) != Some(run) {
        // Cancelled or left meanwhile, but the server may have stored the login anyway.
        if matches!(result, Ok(Answer::Linked(_))) {
            crate::app::data::load_hoyolab(state).await;
        }
        return;
    }
    let reread = match result {
        Ok(answer) => {
            edit(flow, |flow| flow.answered(answer));
            false
        }
        Err(Refusal::Typed(refusal)) => edit(flow, |flow| flow.refused(refusal)).unwrap_or(false),
        Err(Refusal::Api(error)) => {
            edit(flow, Flow::request_failed);
            handle_api_error_for(state, generation, error);
            false
        }
    };
    if reread {
        resume(state, flow, generation).await;
    }
}

/// The flow's run, or None once the section that owns it is gone (the owner left the tab
/// while a request was on its way).
fn run_of(flow: Signal<Flow>) -> Option<u64> {
    flow.try_peek().ok().map(|flow| flow.run)
}

/// Changes the flow unless its section is gone.
fn edit<T>(mut flow: Signal<Flow>, change: impl FnOnce(&mut Flow) -> T) -> Option<T> {
    flow.try_write().ok().map(|mut flow| change(&mut flow))
}

/// How often a busy attempt is read again before the screen gives up waiting for it.
const BUSY_READS: u32 = 10;

/// Reads a login still waiting for the owner (after a reload or a return to the tab, or
/// when another request of the login was in the way). While that request still runs, the
/// screen keeps its step and reads again every second.
pub(crate) async fn resume(state: Signal<AppState>, flow: Signal<Flow>, generation: u64) {
    let Some(run) = run_of(flow) else {
        return;
    };
    for read in 1..=BUSY_READS {
        let attempt = api::get::<Attempt>("/me/hoyolab/login").await;
        if !generation_matches(state, generation) || run_of(flow) != Some(run) {
            return;
        }
        let busy = edit(flow, |write| {
            let Ok(attempt) = attempt else {
                write.sending = false;
                return false;
            };
            let busy = write.resumed(attempt) && write.active() && read < BUSY_READS;
            write.sending = busy;
            busy
        })
        .unwrap_or(false);
        if !busy {
            return;
        }
        crate::platform::sleep_ms(1_000).await;
        if !generation_matches(state, generation) || run_of(flow) != Some(run) {
            return;
        }
    }
}

/// Drops the waiting attempt on the server; the screen is reset by the caller.
pub(crate) async fn cancel() {
    let _ = api::send("DELETE", "/me/hoyolab/login", None).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt(state: &str) -> Attempt {
        Attempt {
            state: state.to_owned(),
            email_hint: Some("s***@example.test".to_owned()),
            captcha: (state == "captcha_required").then(|| challenge(4)),
            resend_available_at: None,
        }
    }

    fn challenge(version: u8) -> Challenge {
        serde_json::from_value(json!({
            "version": version, "session_id": "synthetic-session", "gt": null,
            "challenge": null, "new_captcha": true, "captcha_id": "synthetic-id",
            "risk_type": "slide", "user_info": null, "api_server": "gcaptcha4.captchami.com"
        }))
        .unwrap()
    }

    fn refusal(error: &str, attempt: Option<Attempt>) -> LoginRefusal {
        LoginRefusal {
            error: error.to_owned(),
            attempt,
            retry_at: None,
            hoyolab_uid: None,
            login_uid: None,
        }
    }

    #[test]
    fn answers_parse_as_a_link_or_a_waiting_attempt() {
        let linked: Answer = serde_json::from_value(json!({
            "state": "linked", "hoyolab_uid": "123", "newly_linked": true, "redemption_started": false
        }))
        .unwrap();
        assert!(matches!(
            linked,
            Answer::Linked(Linked {
                newly_linked: true,
                ..
            })
        ));
        let waiting: Answer = serde_json::from_value(json!({
            "state": "email_code_required", "expires_at": "2026-12-05T10:00:00Z",
            "email_hint": "s***@example.test", "captcha": null, "captcha_for": null,
            "resend_available_at": null, "code_attempts_left": 5
        }))
        .unwrap();
        assert!(
            matches!(waiting, Answer::Attempt(ref attempt) if attempt.state == "email_code_required")
        );
        // The static message is never kept.
        let refusal: LoginRefusal = serde_json::from_value(json!({
            "error": "wrong_credentials", "message": "HoYoverse refused the account or password", "attempt": null
        }))
        .unwrap();
        assert!(!format!("{refusal:?}").contains("refused the account"));
    }

    #[test]
    fn the_progress_lists_only_the_steps_hoyoverse_asked_for() {
        let mut flow = Flow::start();
        assert!(flow.optional_note());
        assert_eq!(
            flow.marks().unwrap(),
            vec![
                ("hoyoverse.step_account", Mark::Current),
                ("hoyoverse.step_done", Mark::Upcoming)
            ]
        );
        flow.answered(Answer::Attempt(Box::new(attempt("captcha_required"))));
        assert!(!flow.optional_note());
        assert_eq!(flow.captcha_round, 1);
        flow.answered(Answer::Attempt(Box::new(attempt("captcha_required"))));
        assert_eq!(flow.captcha_round, 2, "a new check starts a new widget");
        assert_eq!(
            flow.marks().unwrap(),
            vec![
                ("hoyoverse.step_account", Mark::Done),
                ("hoyoverse.step_captcha", Mark::Current),
                ("hoyoverse.step_done", Mark::Upcoming)
            ]
        );
        flow.answered(Answer::Attempt(Box::new(attempt("email_code_required"))));
        assert_eq!(
            flow.marks().unwrap()[2],
            ("hoyoverse.step_email", Mark::Current)
        );
        flow.answered(Answer::Linked(Linked {
            state: LinkedTag::Linked,
            hoyolab_uid: "123".to_owned(),
            newly_linked: false,
        }));
        let marks = flow.marks().unwrap();
        assert_eq!(marks.len(), 4);
        assert!(marks[..3].iter().all(|(_, mark)| *mark == Mark::Done));
        assert_eq!(marks[3], ("hoyoverse.step_done", Mark::Current));
        flow.step = Step::Stopped(Stop::Unknown);
        assert_eq!(flow.marks(), None);
    }

    #[test]
    fn refusals_land_on_the_step_and_problem_the_screen_shows() {
        let mut flow = Flow::start();
        flow.sending = true;
        assert!(!flow.refused(refusal("wrong_credentials", None)));
        assert_eq!(
            (flow.step.clone(), flow.problem.clone()),
            (Step::Account, Some(Problem::Password))
        );
        assert!(!flow.sending);

        let mut limited = refusal("rate_limited", None);
        limited.retry_at = Some("2026-12-05T10:00:00Z".to_owned());
        flow.refused(limited);
        assert_eq!(
            flow.problem,
            Some(Problem::RateLimited(Some(
                "2026-12-05T10:00:00Z".to_owned()
            )))
        );
        // A limit inside a waiting step keeps that step, without a time.
        flow.refused(refusal(
            "rate_limited",
            Some(attempt("email_code_required")),
        ));
        assert!(matches!(flow.step, Step::Email { .. }));
        assert_eq!(flow.problem, Some(Problem::RateLimited(None)));

        flow.refused(refusal("code_wrong", Some(attempt("email_code_required"))));
        assert_eq!(flow.problem, Some(Problem::CodeWrong));
        // A failed check needs a new one: the step stays without a widget.
        flow.refused(refusal(
            "captcha_failed",
            Some(Attempt {
                captcha: None,
                ..attempt("captcha_required")
            }),
        ));
        assert_eq!(
            (flow.step.clone(), flow.problem.clone()),
            (Step::Captcha(None), Some(Problem::CaptchaFailed))
        );
        flow.refused(refusal("upstream_unreachable", None));
        assert_eq!(
            (flow.step.clone(), flow.problem.clone()),
            (Step::Captcha(None), Some(Problem::Unreachable))
        );
        flow.refused(refusal("login_not_started", None));
        assert_eq!(flow.problem, Some(Problem::Expired));

        let mut mismatch = refusal("account_mismatch", None);
        mismatch.hoyolab_uid = Some("123".to_owned());
        mismatch.login_uid = Some("456".to_owned());
        flow.refused(mismatch);
        assert_eq!(
            flow.step,
            Step::Stopped(Stop::Mismatch {
                got: "456".to_owned(),
                linked: "123".to_owned()
            })
        );
        for unknown in ["upstream_unknown", "invalid_input", "synthetic_new_code"] {
            let mut flow = Flow::start();
            flow.refused(refusal(unknown, None));
            assert_eq!(flow.step, Step::Stopped(Stop::Unknown), "{unknown}");
        }
        // Another request in the way: read the attempt again unless it came along.
        let mut flow = Flow::start();
        assert!(flow.refused(refusal("login_busy", None)));
        assert!(!flow.refused(refusal("wrong_step", Some(attempt("captcha_required")))));
        assert!(matches!(flow.step, Step::Captcha(Some(_))));
        // A busy attempt keeps the step (another request still runs); a waiting one is
        // picked up, also by a section that shows no login yet.
        assert!(flow.resumed(attempt("busy")));
        assert!(matches!(flow.step, Step::Captcha(Some(_))));
        let mut idle = Flow::default();
        assert!(!idle.resumed(attempt("email_code_required")));
        assert!(matches!(idle.step, Step::Email { .. }));
        assert!(!flow.resumed(attempt("none")));
        assert_eq!(flow.step, Step::Account);
        // A vanished attempt sends the owner back to the form.
        flow.answered(Answer::Attempt(Box::new(attempt("none"))));
        assert_eq!(
            (flow.step.clone(), flow.problem.clone()),
            (Step::Account, Some(Problem::Expired))
        );
    }

    #[test]
    fn a_sent_check_result_is_not_offered_again_after_a_refusal() {
        let mut flow = Flow::start();
        flow.answered(Answer::Attempt(Box::new(attempt("captcha_required"))));
        let round = flow.captcha_round;
        flow.captcha_sent();
        flow.refused(refusal("upstream_unreachable", None));
        assert_eq!(
            (flow.step.clone(), flow.problem.clone()),
            (Step::Captcha(None), Some(Problem::Unreachable))
        );
        assert!(flow.captcha_round > round, "the spent widget is removed");
        // A refusal that brings the attempt shows its check as a new widget.
        flow.answered(Answer::Attempt(Box::new(attempt("captcha_required"))));
        flow.captcha_sent();
        flow.refused(refusal("rate_limited", Some(attempt("captcha_required"))));
        assert!(matches!(flow.step, Step::Captcha(Some(_))));
        // A refused reload (nothing sent) keeps the shown check.
        flow.refused(refusal("rate_limited", None));
        assert!(matches!(flow.step, Step::Captcha(Some(_))));
        // A sent result whose request failed without a typed answer is dropped too.
        flow.captcha_sent();
        flow.request_failed();
        assert_eq!(flow.step, Step::Captcha(None));
        assert!(!flow.sending);
    }

    #[test]
    fn the_captcha_result_carries_only_its_version_fields() {
        let result = json!({
            "lot_number": "l", "pass_token": "p", "gen_time": "1", "captcha_output": "o",
            "captcha_id": "synthetic-id", "geetest_validate": "stray", "extra": 1
        });
        let body = captcha_body(&challenge(4), result.as_object().unwrap());
        assert_eq!(
            body,
            json!({"version": 4, "session_id": "synthetic-session", "captcha_id": "synthetic-id",
                   "lot_number": "l", "pass_token": "p", "gen_time": "1", "captcha_output": "o"})
        );
        let v3 = json!({"geetest_challenge": "c", "geetest_validate": "v", "geetest_seccode": "s|jordan"});
        let body = captcha_body(&challenge(3), v3.as_object().unwrap());
        assert_eq!(body["geetest_seccode"], "s|jordan");
        assert_eq!(body.as_object().unwrap().len(), 5);
    }

    #[test]
    fn codes_are_trimmed_and_checked_before_sending() {
        assert_eq!(clean_code(" 482 913 "), Some("482913".to_owned()));
        assert_eq!(clean_code(""), None);
        assert_eq!(clean_code("12-34"), None);
        assert_eq!(clean_code(&"1".repeat(17)), None);
    }
}
