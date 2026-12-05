# Dashboard operations

This document is the deployment and recovery contract for the Dashboard web session service. The user has authorized real HoYoLAB access and manual and scheduled reward receipt for hobby use. These are normal features when `HOYOLAB_COOKIE_KEY` encryption is configured and existing link verification succeeds; automatic rewards default OFF and users enable them through the existing UI.

## Before serving

1. Provision a dedicated PostgreSQL database.
2. Generate `HOYOLAB_COOKIE_KEY` outside the repository as 32 random bytes encoded as 64 hex characters. Keep it in secret storage, not in repository files, shell history, logs, or commits.
3. Configure `DATABASE_URL`, `PUBLIC_ORIGIN`, optional `RP_ID`, `BIND_ADDR`, `SESSION_TTL_DAYS`, `TIMEZONE_OFFSET`, `HOYOLAB_COOKIE_KEY`, and optional `DASHBOARD_UI_DIR` in the process environment or private deployment secret store.
4. Build the Dioxus Web UI with `wasm32-unknown-unknown` and a compatible `dx` 0.7.10 CLI. Install via `cargo install dioxus-cli --version 0.7.10 --locked` or use an official matching prebuilt verified against upstream checksums.
5. Run migrations before starting the server:

```console
rustup target add wasm32-unknown-unknown
dx build --package attos-dashboard-ui --platform web --release
cargo run -- migrate
cargo run -- serve
```

For first setup, create the initial administrator only while the `users` table is empty. Pass the temporary password on standard input so it is not visible in process arguments:

```bash
read -r -s -p 'Temporary password: ' temporary_password
printf '\n'
printf '%s' "$temporary_password" | cargo run -- bootstrap-admin admin
unset temporary_password
```

The default `DASHBOARD_UI_DIR` is `target/dx/attos-dashboard-ui/release/web/public`. Deployment should copy or mount only that public directory; do not commit generated bundles or expose the whole `target/dx` tree/source directory. Startup fails if `DASHBOARD_UI_DIR/index.html` is absent.

## Public origin, TLS, and cookies

- Use an HTTPS reverse proxy for real deployment. `PUBLIC_ORIGIN` must be the exact browser origin and must match state-changing request `Origin` headers.
- WebAuthn requires a DNS RP ID. `http://localhost` is allowed for local development; production should use HTTPS DNS names, not IP literals.
- HTTPS deployments use the `__Host-attos_session` HttpOnly SameSite=Strict Secure cookie. Local non-secure localhost uses `attos_session` without the `__Host-` prefix.
- Sessions have a fixed configured lifetime, default 7 days. Access does not extend them; password rotation revokes other sessions and preserves the current session deadline.
- The Dioxus browser client uses same-origin credentials and must not store secrets in localStorage or set Cookie/Origin headers manually.
- The Dioxus HTML shell is served with CSP for DX 0.7.10's external module loader, using `script-src 'self' 'wasm-unsafe-eval'` without `'unsafe-inline'` or general `'unsafe-eval'`; `style-src 'self'`, `connect-src 'self'`, `object-src 'none'`, `frame-ancestors 'none'`, and `base-uri 'none'` remain required. The release bundle/CSP has passed a Chromium check against local synthetic API fixtures.

## Secrets, backups, and key changes

- HoYoLAB Cookie plaintext is never returned by API responses. Stored credentials are AES-256-GCM sealed with AAD including owner and verified UID context.
- Back up PostgreSQL and the cookie key consistently. Restoring the database without the matching key, or changing AAD/key material, fails closed because stored cookies cannot be opened.
- Rotate the key offline: stop the server, back up the database, then run `attoshoyodashboard rekey` with the current key in `HOYOLAB_COOKIE_KEY` and the new one in `HOYOLAB_COOKIE_KEY_NEW` (for Compose: `docker compose run --rm -e HOYOLAB_COOKIE_KEY_NEW=… app rekey`). Every stored Cookie is re-encrypted in one transaction; any row the current key cannot open aborts the rotation unchanged. Then set `HOYOLAB_COOKIE_KEY` to the new key and start the server. Decoy passkey-login credential IDs derive from this key and change with it.
- Users can remove their stored Cookie from the HoYoLAB link page; the ciphertext is deleted and the link waits for a Cookie from the same HoYoLAB account.
- Do not read production `.env` or dump secrets for troubleshooting. Use sanitized error codes and local synthetic tests.

## API tokens

- Users issue, list, and revoke their own API tokens (scope `read` or `run`, at most 10) from the security settings; the plaintext `ahd_…` value is shown once and only its SHA-256 is stored. Issuing and revoking need a session; a token can never manage tokens.
- An administrator's password reissue, disable, or deletion request revokes the user's API tokens with the sessions. The user's own password change keeps them. Revocation deletes the row; `account_audit` records `api_token_created` / `api_token_revoked`.
- App push (UnifiedPush): an app installation may store a Web Push subscription (`PUT /api/v1/me/notifications/app-devices/{id}/push`). The endpoint must pass the Webhook URL rules (HTTPS on a public DNS name, no credentials, IP literals or local names, at most 1000 bytes); it is sealed with its keys in `app_devices.push_subscription` (AES-256-GCM, key derived from `HOYOLAB_COOKIE_KEY`, bound to the device id). The server's VAPID key is also derived from `HOYOLAB_COOKIE_KEY`, so push needs that key (503 without it). When a notice enters the app inbox, the server POSTs an encrypted wake-up (aes128gcm, VAPID, `TTL: 3600`, `Topic: ahd-inbox`) to each subscribed installation, without redirects and with a 10 s timeout; the wake-up names no notice and the app reads its inbox. A 404/410 answer removes the subscription; removing the installation, disabling the user and a deletion request remove it too. After `rekey`, stored subscriptions can no longer be opened and are dropped at the next push; the app registers again on its next start (the VAPID key changes as well), and the inbox poll covers the gap.

## Settings transfer

- Users download their own settings (`ahd-settings` version 1 JSON: reward schedules, game UID visibility, per-UID redemption-code modes, notification choices) from Settings → Settings transfer in the web UI and import them on another instance. The file never contains HoYoLAB Cookies, the Webhook URL, passwords, passkeys, sessions or API tokens; after a move the user links HoYoLAB again and re-enters the Webhook URL. It is not a server backup: back up PostgreSQL and the cookie key for that.
- Import is session-only, previews every change, applies in one transaction, and skips UIDs or rewards the importing account does not have (they are never created). Rewards and UID visibility need a verified HoYoLAB link first, so import after linking.

## Redemption codes

- The server keeps one shared list of redemption codes for Genshin Impact and Honkai: Star Rail, fetched from a third-party list (`CODES_SOURCE_URL`, default `https://hoyo-codes.seria.moe/`, which Hoyo Buddy publishes; `GET <url>codes?game=genshin` and `game=hkrpg`, no credentials). Only HTTPS is accepted (plain HTTP only for `localhost`, `127.0.0.1` or `[::1]`, for a local mock). Nothing in wave 1 contacts HoYoLAB or changes stored Cookies.
- The source is untrusted and may change or disappear. Each request is bounded (15 s, 5 s to connect, 256 KiB body, at most 3 redirects and only within the same scheme, host and port); rows are validated (codes 4–32 ASCII letters/digits, upper-cased; reward text stripped of markup and cut to 300 characters; 200 rows per game and fetch) and invalid rows are counted and dropped. A failed fetch never removes or changes known codes. Logs, the admin view and `/metrics` carry only an error class (`timeout`, `connect`, `http_status`, `redirect`, `too_large`, `invalid_payload`, `storage`), never the source's body.
- Administrators control the feature in the database, not the environment (`GET/PUT /api/v1/admin/codes`, session only): a server-wide stop switch (stopped: no fetches and no announcements; user settings stay) and the fetch interval (60–1440 minutes, default 180). The worker re-reads both every minute, so no restart is needed. After a failure it retries after 15 minutes, doubling up to the interval. The view shows the last attempt and success, consecutive failures, the last error class, the next due time and listed/unlisted counts per game. If the source is gone for good, stop the feature or point `CODES_SOURCE_URL` at a compatible list.
- Users choose per verified game UID: `off` (default), `notify` (one summary notice per fetch run listing new codes with their official redemption pages) or `auto` (redeem every listed code on HoYoLAB). `auto` needs a Cookie registered with `cookie_token_v2`; existing users must register their Cookie again (a Cookie update without it turns `auto` into `notify`). Codes already listed when a UID is switched on, and codes from the very first fetch of a game, are never announced. Cookie removal turns every UID off; user deletion removes the modes and results with the UIDs. Codes unlisted for 90 days are deleted.

### Automatic redemption

- **Status.** Confirmed in production on 2026-11-24 (web 2.3.1, after the 18:01 JST deploy): with the Cookie registered earlier, a Star Rail code was answered `cookie_invalid` with `retcode=-1071`; after the owner logged out of HoYoLAB, logged in again and registered the freshly copied Cookie, the answers were `already_used` (`-2018`, Star Rail, entered and listed), `redeemed` (`0`, Genshin, one entered and three listed codes) and `already_used` (`-2017`, Genshin, two listed codes). So the cause of "Cookie invalid" is a stale `cookie_token_v2`, a fresh hoyolab.com Cookie redeems, the Genshin GET and the three redemption cookies work, and the Star Rail POST is accepted (a Star Rail success has not been seen yet). How long a `cookie_token_v2` stays valid is still unknown. Details and the remaining open points: `docs/hoyolab/code-redemption.md`.
- **Stopping it.** Turn the feature off in the admin page (`PUT /api/v1/admin/codes` with `enabled: false`). The switch is re-read right before every request, so at most the request already in flight completes; fetches, announcements and runs stop until it is on again. User modes and the ledger stay. Shutting the server down also stops runs; a request cut off by shutdown is recorded as `unknown` at the next start and never resent.
- **Pacing.** Requests to one HoYoLAB account are 7 s apart (30 s after a cooldown answer), at most 10 per account per run, 4 users at a time; runs follow each catalogue fetch (default every 3 hours) plus users' manual "redeem now" (3 per 10 minutes), code entries (10 per 10 minutes) and "redeem all listed codes" (2 per 10 minutes).
- **Redeeming the listed codes for UIDs outside `auto`.** `POST /api/v1/code-redemption/listed` queues every currently listed code once for the user's `off`/`notify` UIDs (ledger `source = 'bulk'`, `state = 'pending'`), without changing their modes. A long list is not sent at once: the pacing and the cap above apply, and the rest continues in the following runs, so the queue drains over several catalogue runs (about 3 hours apart by default) unless the user presses "redeem now". `ahd_code_ledger{state="pending"}` shows the waiting rows; a queued code the source stops listing is deleted from the ledger before it is sent. There is no per-user cancel: stopping the feature (above) holds every queue, and the rows wait (like entered codes) while the user's Cookie is removed or redemption is paused. Not exercised against HoYoLAB yet (tests use local mocks only).
- **What a redemption logs.** With `RUST_LOG=info`, each request logs `redemption code answered` with `game`, `source`, `outcome` and `retcode` (HoYoLAB's number, `none` after a transport or parse failure), never the code, user, UID, Cookie, message or upstream body. `ahd_code_redemptions_total{game,outcome}` counts the same class and `ahd_code_redemption_cookie_retcodes_total{game,retcode}` the Cookie-invalid answers by number; `ahd_code_ledger{state="redeemed"}` grows and `state="sending"` returns to 0. The number is also stored per row (`redemption_ledger.retcode`) and returned by the API (`retcode` in `GET /api/v1/code-history`, `action_retcode` in `GET /api/v1/code-redemption`), but the Codes tab no longer shows it (web and app 2.3.2; 2.3.1 showed it while the cause was being found): operators read the number in the log and in `/metrics` only.
- **Recovery logs.** `redemption requests of unknown outcome recorded` at start-up counts `sending` rows turned `unknown` after a crash or shutdown.
- **Lifecycle.** Cookie removal turns every mode `off` and clears the pause; the ledger stays so re-registration resends nothing. User deletion removes the ledger with the UIDs. Codes HoYoLAB called expired or invalid are kept server-wide in `redemption_code_rejections` and never sent again.

### Token renewal from a stored stoken

- **What it is.** A link may hold an `stoken` (v2) and `mid` next to its Cookie (pasted with the Cookie for now; AHD's own HoYoverse login comes later). When HoYoLAB rejects a token (retcode `-100`, `10001` or `-1071`), the server asks HoYoverse once for a fresh `ltoken_v2` and `cookie_token_v2`, checks them with the same two identity requests as a Cookie registration (they must name the link's verified HoYoLAB UID), stores them and resends the rejected request once. There is no periodic or proactive renewal. Sources and rules: `docs/hoyolab/stoken.md`.
- **New outbound host.** `sg-public-api.hoyoverse.com` (`POST /account/ma-passport/token/getBySToken`), HTTPS, 20 s timeout, only right after a rejection of a link that holds an stoken. Allow it in egress filters next to the HoYoLAB hosts.
- **Where it triggers.** Code redemption (renew, put the row back to `pending`, admit and resend the same code once; at most one renewal per user run), reads (game status, calendar, endgame modes, reward status, roles sync and the stored-Cookie verification: renew and read once more) and the daily check-in (a GET before the POST is renewed and repeated; a rejected POST only renews, because the may-have-sent guard already records it, and the confirming GET uses the fresh tokens; the POST is never resent).
- **What stays as before.** A failed renewal (network, unreadable answer, unclassified retcode, or the fresh tokens rejected too) leaves everything as without renewal: reads and the check-in mark the link `cookie_invalid`, redemption pauses with `code_action_required`. Renewal keeps `credential_version` (the account does not change), so planned runs, the ledger and pauses are not touched; a Cookie update still clears pauses.
- **Refused stoken.** When HoYoverse answers `-100`, `10001` or `-1071`, or the fresh tokens name another account, the stoken is removed from the sealed credentials and `renewal_rejected_at` is set. The "Cookie invalid" and "code redemption paused" notices then ask for a new HoYoverse login (or a new Cookie); `GET /api/v1/me/hoyolab` reports `renewal_rejected: true`. Registering a new Cookie clears it. Users without an stoken see the old notice text.
- **What the operator sees.** With `RUST_LOG=info` each renewal logs `HoYoLAB token renewal` with `trigger` and `outcome` (warnings `stoken refused` / `stoken renewal failed` carry the retcode class only); redemption logs `redemption code answered; resending once with renewed tokens` for the rejected answer. `ahd_hoyolab_token_renewals_total{trigger,outcome}` counts renewals (`trigger`: `redemption`, `read`, `checkin`; `outcome`: `renewed`, `stoken_rejected`, `failed`) and `ahd_hoyolab_renewal_links` the links holding an stoken. The audit table records `hoyolab_credentials_renewed` and `hoyolab_stoken_rejected`. No log, metric, audit row, API response or settings export contains the stoken or a token.
- **Lifecycle.** Cookie removal and user deletion delete the stoken with the Cookie; a Cookie update without an stoken drops it. Disabling a user or reissuing their password keeps it, like the Cookie (a disabled user is never renewed). API tokens reach nothing new.

### When a user sees "Cookie invalid"

The Codes tab shows the result word "Cookie invalid" and a notice that pauses redemption for that user. The cause seen in production is a stale `cookie_token_v2` (`retcode=-1071`). A link with a stored stoken reaches this only after the renewal above failed: check `ahd_hoyolab_token_renewals_total{trigger="redemption"}` and `renewal_rejected`; a refused stoken needs a new HoYoverse login (or the steps below).

1. Ask the user to log out of HoYoLAB, log in again, copy the Cookie at once (the steps in the Cookie help of HoYoLAB link: `ltoken_v2`, `ltuid_v2`, `ltmid_v2`, `cookie_token_v2`, `account_id_v2`, and `account_mid_v2` when present) and register it in HoYoLAB link. Registering resumes redemption; the paused codes go back to pending and are sent in the next run (or at once with "Redeem pending codes now").
2. Registering the same old Cookie again does not help; the notice says so when the refusal came right after a Cookie update.
3. Do not press "Redeem pending codes now" repeatedly with the old Cookie: every press after a Cookie answer sends one more request with it. To stop everything at once, switch the feature off in the admin page (`enabled: false`); the switch is re-read before every request.
4. To see the number: `journalctl -u docker-attos-hoyo-dashboard.service | grep 'redemption code answered'` on attobox (the line ends with `retcode=…`), or `ahd_code_redemption_cookie_retcodes_total{game,retcode}` in Prometheus. What it means:
   - `-1071`: stale `cookie_token_v2`, the case above.
   - `-100`, `10001`: also classified Cookie-invalid from public sources only (not seen in production); try the same steps.
   - `-1073`: HoYoLAB did not find that UID/server on the Cookie's account. Only that UID stops (the history says "UID not found"); compare the UID's server in HoYoLAB link with the game.
   - CAPTCHA numbers (`10035`, `5003`, `10041`, `1034`): redeem once on the official page, then select Resume.
   - Anything else: `unknown`, never resent; add the number to the table in `docs/hoyolab/code-redemption.md`.

## Logging, health, and metrics

- `RUST_LOG` selects log levels (default `info`, e.g. `info,attoshoyodashboard=debug`); `LOG_FORMAT=json` writes one JSON object per line. Logs never include Cookie values, credentials, request payloads, or raw upstream errors.
- `GET /health` returns `{"status":"ok","worker":"ok"}`. `worker` is `disabled` without `HOYOLAB_COOKIE_KEY`; if the reward worker has not ticked for 120 s the response is 503 with `{"status":"degraded","worker":"stalled"}`.
- `GET /metrics` exists only when `METRICS_TOKEN` (16+ visible ASCII characters) is set, and requires `Authorization: Bearer <METRICS_TOKEN>`. It reports user, link, reward-run (`ahd_reward_runs{state}`, all retained runs) and reward-setting counts, `ahd_reward_runs_ended_24h{state}` (runs that ended in the last 24 hours, every final state reported, 0 when none), `ahd_api_tokens{scope}`, `ahd_app_devices{delivery}` (registered app installations with a UnifiedPush subscription, `push`, or polling only, `poll`), the counter `ahd_app_push_requests_total{outcome}` (push requests since start: `sent`, `gone` = the push server answered 404/410 or the subscription was unreadable and was removed, `failed` = any other answer or no answer; the notice then waits for the app's poll), the redemption-code series `ahd_codes_catalogue{game,state}` (codes in the shared list, `listed` or `unlisted`), the counters `ahd_codes_fetches_total{game,outcome}` (`ok` or an error class), `ahd_codes_rejected_rows_total{game}` (source rows dropped by validation) and `ahd_codes_announcements_total` (summary notices sent), all since start and with every label reported, the counter `ahd_code_redemptions_total{game,outcome}` (HoYoLAB answers since start, every class reported: `redeemed`, `already_used`, `expired`, `invalid`, `not_for_account`, `rank_too_low`, `cookie_invalid`, `captcha_required`, `no_game_account`, `cooldown`, `unknown`), the counter `ahd_code_redemption_cookie_retcodes_total{game,retcode}` (Cookie-invalid answers by HoYoLAB number: `-1071`, `-100`, `10001`, all reported), the gauges `ahd_code_ledger{state}` (ledger rows per state, including `sending` and `unknown`), `ahd_code_auto_users` and `ahd_code_action_required_users`, the counter `ahd_hoyolab_token_renewals_total{trigger,outcome}` (token renewals from a stored stoken since start, every label reported) and the gauge `ahd_hoyolab_renewal_links` (links holding an stoken), and the worker heartbeat age in Prometheus text format.
- Per-user link health is in the admin page's user list (`GET /api/v1/admin/users`, session only): link state, last successful game status fetch, per game the auto-claim flag and the last ended reward run (state, time, sanitized error class of its last attempt). "Needs attention" marks a `cookie_invalid` link or, on a verified link, a reward setting in `action_required` or a last ended run that is `failed`, `action_required` or `unknown`; the filter next to the search shows only those users. The list reads stored rows only and never calls HoYoLAB; old runs drop out after `REWARD_HISTORY_DAYS`. `/metrics` keeps reporting totals only.
- Schedules use `TIMEZONE` (IANA name, DST aware; a time skipped by DST runs at the first minute after the gap, a repeated time at its first occurrence) when set, otherwise the fixed `TIMEZONE_OFFSET`.
- Tuning: `REWARD_HISTORY_DAYS` (1–90, default 5), `STATUS_CACHE_TTL_MINUTES` (1–60, default 5), `CALENDAR_CACHE_TTL_MINUTES` (5–1440, default 60; event calendars, refetched early once a banner or event has started or ended since the fetch, and not before `STATUS_CACHE_TTL_MINUTES` after a failed refresh), `RESOURCE_HISTORY_DAYS` (7–90, default 7; resin and Trailblaze Power snapshots, one per successful status fetch, pruned by the hourly maintenance 90 minutes after this age so the snapshot before the window can anchor it; the dashboard summarizes the last 7 days, so shorter retention is rejected), `CHALLENGE_CACHE_TTL_MINUTES` (5–1440, default 60; endgame challenge summaries, refetched early once a period has ended since the fetch, and after `STATUS_CACHE_TTL_MINUTES` when one mode failed), `REWARD_MAX_ATTEMPTS` (1–4, default 4), `REWARD_RETRY_DELAY_SECONDS` (1–600, default 10).

## Availability and shutdown

- The Dashboard is a single-process, single-instance service. There is no HA or distributed job queue; deployment downtime during update is accepted.
- SIGINT/SIGTERM stop new operations, mark HoYoLAB work as closing, and drain bounded in-flight work/confirmation before the process exits.
- Disabling a user blocks new API access/jobs and revokes sessions and API tokens. Re-enabling does not revive old sessions and turns automatic rewards off.

## HoYoLAB availability and evidence limits

- Normal integration and manual/scheduled rewards retain fresh account/community identity, Cookie-claim and roles consistency checks, same-UID update checks, verified-link requirements, authentication, authorization, and account lifecycle checks. Cookie UID alone is not ownership proof.
- Owner serialization, transaction/row locks, durable may-have-sent recording **before** POST, and daily GET `is_sign` confirmation remain required. An uncertain POST is never resent; use GET-only confirmation and otherwise retain unknown status. Do not clear guards to force another POST.
- Endgame challenge summaries (`GET /api/v1/game-accounts/{id}/challenges`) issue one GET per mode (3 for Genshin, 4 for Star Rail) when the cache is not fresh. Their field names come from genshin.py and have not been checked against live responses; the live GET suite does not cover these endpoints. If a summary shows only unknown values for a mode, compare the upstream shape before changing the parser, and never log the payloads.
- Event calendars (`GET /api/v1/game-accounts/{id}/calendar`) issue one upstream request per refresh: Genshin `POST /act_calendar` (body only `role_id`/`server`; genshin.py's `get_genshin_event_calendar`, a read-only query that changes nothing) and Star Rail `GET /get_act_calender`. The field names come from genshin.py and are unverified; the live GET suite does not cover them. Genshin `GET /activities` is not used: its per-event keys carry no link to the calendar's event IDs. Featured images are kept only for the CSP image hosts.
- The time at cap (`GET /api/v1/game-accounts/{id}/resource-history`) reads stored snapshots only and never calls HoYoLAB; snapshots come from status fetches the dashboard and the notification worker (every 15 minutes for users with notification settings, plus one confirming fetch when a projected near-cap window or cap passes) already make. Users who neither open the dashboard nor use notifications get few snapshots, so most of their week shows as unknown instead of a guess: only intervals of at most 90 minutes whose next snapshot matches the projection (and the first 90 minutes after the latest snapshot) count as at cap. Hiding a UID deletes its snapshots at once; the hourly maintenance also removes snapshots of hidden or undetected UIDs and those older than `RESOURCE_HISTORY_DAYS` plus 90 minutes. A snapshot that cannot be stored is logged as the warning `resource history snapshot not recorded` and does not fail the status response. No `/metrics` gauge is exported for it (the value is per user and UID and drives no operational decision).
- User-approved availability is not scientific proof of live token-to-UID binding, roles principal consistency, or the full reward contract. Only one real account is available; synthetic multiple identities cannot establish live binding.
- The user reported the current read-only GET suite passed (1 passed, 0 failed, 0 ignored; 3.72s). It checks accounts and both games' daily_info/daily_home/index/daily_note access, not account_identity/community_identity or reward POSTs. No live POST result has been reported. Additional evidence collection must stay within its approved scope; do not log Cookie values, credentials, payloads, or raw upstream errors.

## Verification commands

Use commands appropriate to the change under review, for example:

```console
cargo fmt --all -- --check
cargo check --locked
cargo check --locked --workspace --all-targets
cargo test --locked --workspace --all-targets -- --test-threads=2
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo check --locked -p attos-dashboard-ui --target wasm32-unknown-unknown
cargo clippy --locked -p attos-dashboard-ui --target wasm32-unknown-unknown -- -D warnings
dx build --package attos-dashboard-ui --platform web --release
```

The final local workspace suite passed **181 tests, one ignored opt-in live test**; native/WASM strict Clippy, backend build, and DX release build passed. Run the compiled UI check with `node dashboard-ui/tests/browser.mjs` after the release build, with Playwright and Chromium installed. If reusing a tool installed outside the repository, set `ATTOS_TEST_PLAYWRIGHT_MODULE` to its module file (for example `/tmp/ui-check/node_modules/playwright/index.js`); missing browser/runtime dependencies fail the check rather than skip it. This fixture tests real browser cookies, serialized auth workflows, failed logout/retry/reload, virtual WebAuthn registration/assertion, ignored unused mutation success bodies with authoritative typed reloads, UID filtering, exactly one public-docs OpenAPI GET without authenticated API calls, mobile docs, and the actual release CSP. Replies are synthetic on implemented API paths, not evidence of backend authorization, physical user verification, or upstream contracts.

Dashboard DB tests require local PostgreSQL tools and isolated temporary clusters. If PostgreSQL tools are outside PATH, set `ATTOS_TEST_PG_BIN` to the directory that contains `initdb` and `pg_ctl`. Browser WebAuthn with a real authenticator, production TLS/reverse-proxy behavior, physical deployment paths, and live upstream contracts remain unverified. They must not be inferred from the synthetic checks.
