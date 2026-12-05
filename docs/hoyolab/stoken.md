# `stoken` と トークンの再発行

AHD は、HoYoLAB の連携に `stoken`（v2）と `mid` を保存でき、HoYoLAB がトークンを拒否したときにだけ、それから新しい `ltoken_v2` と `cookie_token_v2` を発行してもらう（第1波、2026-12）。この文書は、その要求の根拠にした公開ソースと、AHD の決めごとをまとめる。AHD 自身の HoYoverse ログイン（`stoken` の取得、第2波）は下の「HoYoverse ログイン」にまとめる。

## 根拠（公開ソース）

すべて実際の応答で確かめたものではない。genshin.py は commit `beff3b13eebb4ede8947bf3b2aa3f75d4cf85643`、hoyolab-auto は commit `55c8808` を読んだ。

| 項目 | 内容 | ソース |
| --- | --- | --- |
| 再発行の要求 | `POST https://sg-public-api.hoyoverse.com/account/ma-passport/token/getBySToken`、JSON `{"dst_token_types": [...]}` | genshin.py [`routes.py#L270`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/routes.py#L270)、[`manager/cookie.py#L85-L118`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/manager/cookie.py#L85-L118)、hoyolab-auto [`template.js#L702-L770`](https://github.com/torikushiii/hoyolab-auto/blob/55c8808/hoyolab-modules/template.js#L702-L770) |
| ヘッダー | `ds` = `generate_dynamic_secret(DS_SALT["app_login"])`（海外版の DS の形 `t,r,md5(salt=…&t=…&r=…)` に app login の salt）、`x-rpc-app_id: c9oqaq3s3gu8` | genshin.py [`manager/cookie.py#L98-L101`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/manager/cookie.py#L98-L101)、[`constants.py#L139`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/constants.py#L139)、[`utility/ds.py#L22-L27`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/utility/ds.py#L22-L27) |
| Cookie | genshin.py はログインで得た Cookie 一式（`stoken`・`ltuid_v2`・`ltmid_v2`・`account_id_v2`・`account_mid_v2`）に `mid`（= `ltmid_v2`）を足して送る。hoyolab-auto は `stoken` と `mid` だけ | genshin.py [`manager/cookie.py#L92-L94`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/manager/cookie.py#L92-L94)、[`auth/subclients/app.py#L168-L174`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/components/auth/subclients/app.py#L168-L174)、hoyolab-auto [`template.js#L321-L323`](https://github.com/torikushiii/hoyolab-auto/blob/55c8808/hoyolab-modules/template.js#L321-L323) |
| 応答 | `data.tokens[]` の `token_type` 2 が `ltoken_v2`、4 が `cookie_token_v2` | genshin.py [`manager/cookie.py#L111-L118`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/manager/cookie.py#L111-L118)、hoyolab-auto 同上 |
| 再発行の時機 | genshin.py は Cookie 無効（`InvalidCookies`）で要求が拒まれたときに1回だけ再発行し、同じ要求を1回だけ送り直す。並行した拒否は「失敗した要求のトークン」と保存中のトークンを比べて1回にまとめる | genshin.py [`components/base.py#L309-L352`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/components/base.py#L309-L352)、[`manager/managers.py#L571-L601`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/manager/managers.py#L571-L601) |
| Cookie 無効の retcode | `-100`・`10001`・`-1071` が `InvalidCookies` | genshin.py [`errors.py#L281`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/errors.py#L281)、[`#L287`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/errors.py#L287)、[`#L306`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/errors.py#L306) |

hoyolab-auto は2時間ごとにも再発行するが、AHD は拒否のときだけ行う（所有者の決定）。

## AHD の決めごと

- **貼り付け**: Cookie の登録（`PUT /api/v1/me/hoyolab/cookie`）は `stoken` を受け付ける。名前は genshin.py と hoyolab-auto が使う `stoken` だけで、`stoken_v2` はどちらのソースにも現れないので、関係のない Cookie と同じく無視する。値は v2 の `stoken`（`v2_` で始まる）に限る。MID は `mid`、なければ `ltmid_v2`、なければ `account_mid_v2`。`mid` と `ltmid_v2` が違う、`stuid`・`account_id_v2`・`ltuid_v2` のどれかが申告UIDと違う、MIDがない、値が不正、名前の重複は、登録ごと拒む（`cookie_token_v2` と同じ扱い）。`stoken` のない Cookie で更新すると、保存していた `stoken` は消える。
- **保存**: Cookie と同じ暗号文（owner と検証済みUIDに束縛した AES-256-GCM）に入れる。保存形式は今までの文字列の後ろに `; stoken=…; mid=…` を足したもので、古い暗号文はそのまま開ける。API・ログ・メトリクス・監査・設定の書き出しには値を出さない。API は `GET /me/hoyolab` の `renewal_credentials`（`stoken` があるか）と `renewal_rejected`（HoYoverse が拒んだか）の真偽値だけを返す。
- **要求**: `src/hoyolab/client/renewal.rs`。genshin.py の Cookie 一式から ltoken・cookie_token を除いたもの（`stoken`・`mid`・`ltuid_v2`・`ltmid_v2`・`account_id_v2`・`account_mid_v2`）を送り、`dst_token_types` は hoyolab-auto と同じ `[2, 4]`。両方のトークンがそろわない応答は失敗。エラーは retcode の数値だけを残し、メッセージ・本文・トークンは捨てる。
- **`stoken` が拒否されたとみなす retcode**: genshin.py が `InvalidCookies` とする `-100`・`10001`・`-1071`。パスポートサービス自身の retcode を説明したソースはないので、それ以外（ネットワーク、HTTP エラー、読めない応答、分類できない retcode）はすべて「失敗」とし、`stoken` を残して従来どおりに振る舞う。
- **本人確認**: 発行されたトークンは保存の前に、Cookie 登録と同じ2つの本人確認（`account_identity` と `community_identity` がどちらも連携の検証済みUID）を通す。違うアカウントを名乗った場合は、その `stoken` を拒否されたものとして扱う。
- **`credential_version`**: 再発行は上げない。連携が使うアカウント（検証済みUID）は変わらず、上の本人確認がそれを保証するので、計画済みの交換コード・ログインボーナスの実行・キャッシュはそのまま有効で、呼び出し元の1回の送り直し以外に何も再送しない。要対応の状態や台帳にも触れない（それを解くのは従来どおり Cookie の更新か「今すぐ引き換え」）。
- **拒否されたとき**: `stoken` だけを暗号文から消し（トークンは残す）、`renewal_rejected_at` を記録する。次の拒否では再発行を試みない。Cookie 無効の通知と交換コードの要対応の通知は「HoYoverse へのログインをやり直す（または新しい Cookie を登録する）」と案内する。新しい Cookie の登録で記録は消える。
- **単一実行**: 所有者ごとの操作ロック（報酬・交換コード・読み取り・Cookie 更新が共有）の下で行い、ユーザー行のロックの下で連携が同じ（id・`credential_version`・UID・`verified` か `cookie_invalid`）ことを確かめてから読み書きする。保存中のトークンが失敗した要求のものと違えば、HoYoverse に問い合わせずに保存中のものを使う。
- **監査**: `hoyolab_credentials_renewed`、`hoyolab_stoken_rejected`（値は残さない）。

## HoYoverse ログイン（第2波）

利用者が AHD の画面でメールアドレスとパスワードを1回だけ入れ、HoYoverse が求めたときだけ CAPTCHA（Geetest）を自分で解くかメールの認証コードを入れると、AHD がログインで得た `stoken` と `mid` を連携に保存する。連携のない利用者は、このログインで連携そのものを作れる。画面は第3波。

### 根拠（公開ソース）

genshin.py commit `beff3b13eebb4ede8947bf3b2aa3f75d4cf85643`。2026-12-05 に所有者の承認のもと1回だけ本番で確かめた（下の「本番での観測」節）。確かめたのはメール認証の分岐・ログインの成功・`getBySToken` までで、CAPTCHA の分岐と失敗の retcode はまだ実際の応答で見ていない。

| 項目 | 内容 | ソース |
| --- | --- | --- |
| ログインの要求 | `POST https://sg-public-api.hoyoverse.com/account/ma-passport/api/appLoginByPassword`、JSON `{"account": …, "password": …}`（`json=` なので Python の `json.dumps` の空白入り） | [`routes.py#L278`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/routes.py#L278)、[`app.py#L90-L143`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/components/auth/subclients/app.py#L90-L143) |
| 資格情報の暗号化 | アカウントとパスワードを HoYoverse の公開鍵（`LOGIN_KEY_TYPE_1`、2048 ビット RSA）で PKCS#1 v1.5 暗号化し base64（python-rsa の `rsa.encrypt`）。`encrypted=True` なら暗号化済みの値をそのまま送る | [`auth.py#L19-L29`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/utility/auth.py#L19-L29)、[`auth.py#L153-L159`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/utility/auth.py#L153-L159)、[`app.py#L131-L134`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/components/auth/subclients/app.py#L131-L134) |
| ヘッダー | `APP_LOGIN_HEADERS`（`x-rpc-app_id: c9oqaq3s3gu8`、`x-rpc-client_type: 2`、`x-rpc-aigis_v4: true`、`x-rpc-app_version: 4.8.0`、`x-rpc-sdk_version: 2.2.0`）と `x-rpc-device_id`（同じ利用者では毎回同じ値でないと、毎回メール認証になる） | [`auth.py#L49-L55`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/utility/auth.py#L49-L55)、[`app.py#L109-L119`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/components/auth/subclients/app.py#L109-L119) |
| DS | `generate_app_login_ds(body)`：`t,r,md5(salt=…&t=…&r=…&b={空白なしの JSON}&q=)`、`r` は英数字6文字、salt は `DS_SALT["app_login"]` | [`ds.py#L30-L38`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/utility/ds.py#L30-L38)、[`constants.py#L139`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/constants.py#L139) |
| CAPTCHA | retcode `-3101`。応答ヘッダー `x-rpc-aigis` が `{"session_id", "data"}`（`data` は JSON 文字列のこともある）。`data.use_v4` なら v4（`gt` が `captcha_id`、`risk_type`）、なければ v3（`gt`・`challenge`・`new_captcha`）。結果は要求ヘッダー `x-rpc-aigis: {session_id};{base64(json.dumps(結果))}` で送り返す | [`app.py#L145-L158`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/components/auth/subclients/app.py#L145-L158)、[`geetest.py#L56-L80`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/models/auth/geetest.py#L56-L80)、[`geetest.py#L105-L132`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/models/auth/geetest.py#L105-L132)、[`auth.py#L162-L164`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/utility/auth.py#L162-L164) |
| Geetest の部品 | v3 は `api-na.geetest.com`、v4（アプリのログイン）は `gcaptcha4.captchami.com` に対して `initGeetest`／`initGeetest4` を `product: "bind"` で呼び、v4 の `userInfo` は `{"session_id": …}` | [`server.py#L28-L86`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/components/auth/server.py#L28-L86)、[`server.py#L90-L92`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/components/auth/server.py#L90-L92) |
| メール認証 | retcode `-3239`。応答ヘッダー `x-rpc-verify` が `{"risk_ticket", "verify_str"}`（`verify_str` は `{"ticket", "verify_type"}` の JSON 文字列）。最初のコードはサーバーが送る。再送は `POST …/ma-verifier/api/createEmailCaptchaByActionTicket`（`{"action_type": "verify_for_component", "action_ticket": ticket}`、これも `-3101` で CAPTCHA を求めることがある）、確認は `POST …/ma-verifier/api/verifyActionTicketPartly`（`email_captcha`、`verify_method: 2`）。そのあとログインを `x-rpc-verify: json.dumps(チケット)` 付きで送り直す | [`app.py#L160-L163`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/components/auth/subclients/app.py#L160-L163)、[`app.py#L179-L240`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/components/auth/subclients/app.py#L179-L240)、[`routes.py#L281-L284`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/routes.py#L281-L284)、[`verification.py#L21-L40`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/models/auth/verification.py#L21-L40)、[`auth.py#L69-L77`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/utility/auth.py#L69-L77)、[`client.py#L190-L279`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/components/auth/client.py#L190-L279) |
| 成功 | `data.token.token` が `stoken`、`data.user_info.aid` と `.mid` | [`app.py#L165-L177`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/client/components/auth/subclients/app.py#L165-L177) |
| 失敗の retcode | `-3004`・`-3208`（`AccountLoginFail`）、`-3203`（`AccountDoesNotExist`）、`-3202`（`AccountHasLocked`）、`-3205`（`WrongOTP`）、`-3206`（`VerificationCodeRateLimited`）、`-3102`（`GeetestFailed`） | [`errors.py#L325-L331`](https://github.com/seriaati/genshin.py/blob/beff3b13eebb4ede8947bf3b2aa3f75d4cf85643/genshin/errors.py#L325-L331) |

ログインのあと、第1波の `getBySToken`（上の表）で `ltoken_v2` と `cookie_token_v2` を発行する。

### AHD の決めごと

- **要求**: `src/hoyolab/client/login.rs`。ヘッダー・本文・DS は genshin.py とバイト単位で同じ形にした（本文は空白入り、DS は空白なしの JSON、`x-rpc-aigis` と `x-rpc-verify` は Python の `json.dumps` の形）。Cookie は送らない。エラーは retcode の数値だけを残し、メッセージ・暗号化した資格情報・チケット・トークンは捨てる（`Debug` にも出さない）。
- **パスワードの扱い**: 開始の要求本文の平文パスワードは、受け取った直後に HoYoverse の公開鍵で暗号化し、平文のバッファは暗号化の直後、HoYoverse に送る前にゼロで上書きする（`zeroize`。axum から受け取った要求本文のバイト列は、このハンドラーだけが持っているときに限り JSON を読んだ直後にゼロで上書きする。メールのコード・CAPTCHA の結果・貼り付けた stoken の要求本文も同じ。1つのフレームで届いた本文は hyper の読み込みバッファを共有しているのがふつうで、そのときと hyper 自身のバッファ・serde の作業領域は上書きできず、解放されるだけ）。手元に残るのは暗号化した形（AHD は復号できないが、HoYoverse はそれをログインとして受け付けるので秘密として扱う）だけで、CAPTCHA かメールのコードを待つあいだメモリーの試行に入れておく。成功・失敗で続けられないとき・取り消し・置き換え・期限（10分）で捨て、捨てるときに上書きする。ログ・データベース・監査・メトリクス・API の応答には一切出さない。要求本文をログに出すミドルウェアはない。
- **試行**: メモリーだけに持ち、1人1つ（新しい開始は待っている試行を置き換える）。状態は「CAPTCHA 待ち」「メールのコード待ち」で、完了したら消える。1つの要求が試行を扱っているあいだは同じ利用者のほかの要求を `login_busy` で断り、ログインを二重に送らない。期限はタイマーで消すので、利用者が戻らなくても残らない。サーバー全体で同時に256件まで。
- **端末ID（`x-rpc-device_id`）**: 保存しない。Cookie の暗号鍵から HMAC-SHA256 で導いた鍵で利用者IDを署名した値の先頭16文字（`[a-z0-9]`、genshin.py が作る形）。同じ利用者には毎回同じ値になり、ほかの利用者や外からは推測できない。Cookie の暗号鍵を入れ替える（`rekey`）と値が変わり、次のログインで一度メール認証が増える。
- **回数の制限**: 開始は利用者ごと・アカウントごと（正規化したアカウントのハッシュ、アドレスそのものは持たない）にそれぞれ10分に5回。1つの試行の中では、ログインの送信6回・コードの確認5回・コードの再送3回（60秒あける。コードの要求のための新しい CAPTCHA も1回と数える）・コードの要求に付ける CAPTCHA の結果6回まで。取り消しや新しい開始は、HoYoverse がログインを受け付けたあとでも、発行したトークンを本人確認に渡す前なら効き、何も保存しない。超えると `rate_limited`（AHD が次に試せる時刻を知っているときだけ `retry_at`）。
- **連携への保存**: 連携済み（UID あり。Cookie を削除した `removed` を含む）の利用者では、ログインの `aid` が連携の HoYoLAB UID と違えば何も保存せず `account_mismatch`（発行の要求も送らない）。そのあと発行したトークンを Cookie の登録と同じ `accept_verified`（2つの本人確認・ロールの同期・Cookie 無効と交換コードの一時停止の解除・拒否記録の解除）に、新しく登録した Cookie として渡す。連携のない利用者では、その確認が通ったときに初めて連携の行を作る。確認や発行に失敗したら何も残さない（`upstream_unknown`、接続できないときは `upstream_unreachable`）。保存のあと、引き換えを待つコードがあれば引き換えを1回始める。
- **CAPTCHA**: AHD は解かない。利用者のブラウザが Geetest の部品で解き、その結果（`getValidate()`）をそのまま送る。結果が通らなかった（`-3102`、または結果のあとにまた `-3101`）ときは `captcha_failed` で試行を残し、新しい CAPTCHA は `POST /me/hoyolab/login/captcha/refresh` で読み込む。
- **retcode の扱い**: 利用者向けの応答・通知には出さない（所有者の決定、2.3.2 と同じ）。運用者は、ログの `HoYoverse login request refused`（`stage`・`error`）と `/metrics` の `ahd_hoyoverse_login_retcodes_total{step,retcode}` で見る。
- **自動更新をやめる**: `DELETE /me/hoyolab/stoken` は `stoken` と `mid`（と拒否の記録）だけを消し、Cookie とその検証は残す。`credential_version` は変えない。
- **監査**: `hoyolab_hoyoverse_login`（ログインで保存した）、`hoyolab_stoken_removed`、ほかは Cookie の登録と同じ `hoyolab_cookie_verified`。

### 調べた手がかりと違った点

- メール認証の要求（コードの再送・確認）には `x-rpc-device_id` も DS も付かない（genshin.py の `EMAIL_SEND_HEADERS`／`EMAIL_VERIFY_HEADERS`）。AHD も付けない。
- コードの再送も `-3101` で CAPTCHA を求めることがある。CAPTCHA の結果は「ログインの続き」と「コードの再送の続き」の2通りに送り分ける（API の `captcha_for`）。
- 「認証コードの期限切れ」を表す retcode はどのソースにもない。AHD は `-3205` だけを `code_wrong` とし、ほかは `upstream_unknown`。試行そのものの期限（10分）を過ぎると `login_not_started` になる。
- v4 の CAPTCHA は `gt` の値が `captcha_id`（genshin.py のエイリアス）。

## 本番での観測

所有者の承認のもと、所有者本人のアカウントで1回だけ確かめた。AHD はローカルのビルド（コミット `9828f08` のサーバーと UI、一時的な PostgreSQL、合成した AHD 利用者）で、本番のサーバーやデータベースは使っていない。ログインの試行は1回（上限は2回）。交換コードの引き換え・ログインボーナス・そのほかの POST は送っていない。終わったあと、一時的なデータベース・Cookie の暗号鍵・ログ・バイナリを消した。

| 日時（JST） | 内容 | 分かったこと |
| --- | --- | --- |
| 2026-12-05、ログインの開始 | AHD の画面からメールアドレスとパスワードで開始。ログ `step="start" outcome="email_required"`（retcode `-3239`）。CAPTCHA（`-3101`）は出なかった。 | 初めての端末ID（`x-rpc-device_id`）では、CAPTCHA がなくてもすぐメール認証を求められる。最初のコードはHoYoverseが自分で送った（再送の要求は送っていない）。 |
| 同日、約3分後 | メールが届くのが遅く、所有者が気づいたのは約3分後。コードを入れると `step="email_code" outcome="linked"`（21:34:30）。監査 `hoyolab_cookie_verified` と `hoyolab_hoyoverse_login`。連携は `verified`、`renewal_credentials: true`。 | コードの確認・`x-rpc-verify` 付きのログインの送り直し・`getBySToken`（`[2, 4]`）はどれも retcode `0`。発行された `ltoken_v2` と `cookie_token_v2` で2つの本人確認（`account_identity`・`community_identity`）の GET が通り、ロールの同期で2つのゲームアカウント（`os_asia`、`prod_official_asia`）が見つかった。試行の期限（10分）はメールの遅れを入れても足りた。 |
| 同日、続けて | ローカルのデータベースで保存中の `ltoken_v2` を壊し、原神のステータスの読み取り（`GET /api/v1/game-accounts/{id}/status`）を1回だけ送った。HTTP 200 でデータが返った。ログ `HoYoLAB token renewal trigger="read" outcome="renewed"`、監査 `hoyolab_credentials_renewed`、`renewed_at` が入り、`renewal_rejected: false`。`ahd_hoyolab_token_renewals_total{trigger="read",outcome="renewed"}` が 1。 | HoYoLAB は壊したトークンを Cookie 無効として拒み（AHD が再発行を始めるのは `-100`・`10001`・`-1071` だけ。どの番号だったかはログにない）、`getBySToken` が genshin.py の要求の形で新しいトークンを発行し、1回の送り直しが成功した。 |

- `ahd_hoyoverse_login_retcodes_total` には値がなかった（ログインの要求が断られなかったため）。見た retcode は `-3239`（メール認証）と `0`（コードの確認・ログイン・`getBySToken`・読み取りの送り直し）だけ。
- サーバーのログを `v2_` で始まる長い値・`ltoken_v2=`・`cookie_token_v2=`・`stoken=`・メールアドレスで検索して、0件だった。

### まだ確かめていないこと

- CAPTCHA（Geetest v3・v4）の分岐。本物の HoYoverse の CAPTCHA の見た目と、CSP が止める v4 のインライン `<style>` と `data:` の画像の影響。
- 失敗の retcode（`-3004`・`-3208`・`-3203`・`-3202`・`-3205`・`-3206`・`-3102`）と、コードの再送（`createEmailCaptchaByActionTicket`）。
- 拒否された読み取りの retcode。再発行のログの行には retcode がない。
- `stoken` 自身の寿命と、`getBySToken` が `stoken` を拒否したときの retcode。
- 発行された `cookie_token_v2` での交換コードの引き換えと、引き換え・ログインボーナスの経路からの再発行。
- 新しい端末からのログインを知らせるメールを HoYoverse が送るかどうか。
