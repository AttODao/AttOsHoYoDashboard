# 通知の一覧とAndroidアプリへの移植状況

web版が出しているすべての通知について、発生条件・内容・受信者と、Androidアプリへ移植したか（管理者専用として除外したか）をまとめます。通知の条件・文面の正本はサーバーの `src/dashboard/notifications/`（`conditions.rs`・`worker.rs`・`messages.rs`）です。

## 1. 配信経路

| 経路 | 受信者 | 実装 | アプリ |
| --- | --- | --- | --- |
| Webhook（個人） | 各ユーザー | `notifications/delivery.rs`。Discord形式またはJSON。設定 › 通知でURL・形式・言語・出来事を選ぶ | サーバー側の機能なので、アプリからも設定できる（従来どおり） |
| ブラウザのプッシュ通知（Web Push） | — | 削除済み（`push.rs`・`push_subscriptions`・`push-sw.js`・`/me/notifications/push`）。同じ通知はWebhookとアプリの受信箱で届く。登録済みのブラウザは、web版を開いたときに古いService Workerの登録を解除する（`dashboard-ui/src/retired_push.rs`） | — |
| Webhook（管理者） | 管理者チャンネル（1つ） | `notifications/channel.rs` の管理者チャンネル。管理者設定で設定 | 管理者専用のため除外 |
| アプリの受信箱（今回追加） | 各ユーザー（登録したアプリ） | `notifications/app.rs`。Webhookと同じ箇所（`Notifications::deliver`、`notifications/dispatch.rs`）で、同じ通知を受信箱へ入れる。アプリがポーリングして端末に表示する | 移植先 |
| 画面内の表示 | 操作中のユーザー | 保存完了やエラーなどの1行表示（`set_status`）と各画面の状態表示 | web版と同じコードなので、アプリにもそのままある。通知機能ではないので対象外 |

メール、SMS、ブラウザ内のトースト通知（Notification APIを直接使うもの）はありません。

## 2. 個人の通知（すべて移植）

受信者は、その出来事に関係するユーザー本人です。「既定」は通知設定を保存していないときの選択状態で、Webhookとアプリで同じです。Webhookとアプリは、種類ごとに別々にON/OFFできます（`notification_settings.events` がWebhook、`app_events` がアプリ）。どちらの選択も同じ発生条件・同じ重複排除キーを通り、アプリはWebhook URLが未設定でも届きます。

| 種類（`kind`） | 発生条件 | 内容（日本語の例） | 既定 | アプリでタップしたときの画面 |
| --- | --- | --- | --- | --- |
| `reward_failed` | ログインボーナスの自動・手動実行が `failed`・`stopped`・`unknown`・`action_required` で終わった（実行ごとに1回） | 「ログインボーナスを受け取れませんでした」「{ゲーム}: {失敗/結果不明/HoYoLABで追加の確認が必要}。実行履歴を確認してください。」 | ON | 設定 › 報酬 |
| `reward_claimed` | 実行が `success`・`already_claimed` で終わった（実行ごとに1回） | 「ログインボーナスを受け取りました」「{ゲーム}」 | OFF | 設定 › 報酬 |
| `cookie_invalid` | HoYoLAB連携の状態が `cookie_invalid` になった（直近1日以内に更新された連携。Cookieの版ごとに1回） | 「HoYoLABのCookieが使えなくなりました」「HoYoLAB連携から新しいCookieを登録してください。…」（保存した `stoken` をHoYoverseが拒んだ連携では「保存していたHoYoverseのログイン（stoken）でも更新できませんでした。HoYoverseへのログインをやり直すか…」。`stoken` からの再発行に成功したときは連携が `cookie_invalid` にならないので届かない） | ON | 設定 › 連携 |
| `signed_in` | 本人のアカウントへログインがあった（監査ログ `signed_in`、1件ごと） | 「ログインがありました」「{パスワード/パスキー}でログインしました。…」 | OFF | 設定 › 認証・セキュリティ |
| `sign_in_failed` | 本人のアカウントでパスワードが一致しなかった（監査ログ `sign_in_failed`、1件ごと） | 「ログインに失敗しました」「パスワードが一致しませんでした。…」 | ON | 設定 › 認証・セキュリティ |
| `resource_near_cap` | HoYoLABから取得した状態で、天然樹脂・開拓力が上限未満で、取得した時点で上限到達まで「警告する時間」（1〜24時間、既定2時間）以内。前の取得の予測で警告時間に入っただけでは送らず、その時点で取り直して確かめる。使って警告時間の外に戻ると再び通知できる | 「{資源}がまもなく上限です」「{ゲーム} UID {uid}: {現在}/{上限}。{日時}に上限に達します。」 | ON | ダッシュボード |
| `resource_full` | HoYoLABから取得した状態で、天然樹脂・開拓力が上限に達している（予測時刻を過ぎただけでは送らず、その時点で取り直して確かめる）。上限未満に戻ると再び通知できる。アプリの端末内の予測では出さない（4節） | 「{資源}が上限に達しました」「{ゲーム} UID {uid}: {上限}/{上限}。これ以上は回復しません。」 | ON | ダッシュボード |
| `expeditions_done` | 実行中の派遣がすべて完了した。未完了が出ると再び通知できる | 「派遣がすべて完了しました」「{ゲーム} UID {uid}: {件数}件の報酬を受け取れます。」 | ON | ダッシュボード |
| `transformer_ready` | 参量物質変化器が使用可能になった（原神）。使用後に再び通知できる | 「参量物質変化器が使えます」「原神 UID {uid}」 | ON | ダッシュボード |
| `daily_unfinished` | サーバーのタイムゾーンで「デイリーの通知時刻」（既定21:00）を過ぎ、デイリー（原神の依頼、スターレイルの活躍度）が未完了。1日1回 | 「デイリーがまだ終わっていません」「{ゲーム} UID {uid}: {完了}/{全体}」 | ON | ダッシュボード |
| `weekly_unfinished` | 日曜の「週間の通知時刻」（既定15:00）以降に、週ボスの割引・歴戦余韻・模擬宇宙が残っている。ISO週ごとに1回 | 「週間項目が残っています」「{ゲーム} UID {uid}: {項目}。週の切り替わり前に済ませましょう。」 | ON | ダッシュボード |
| `code_available` | 交換コードのモードが `notify`（通知のみ）のUIDがあり、サーバーの一覧の取得（既定3時間ごと）で、そのUIDのモードをONにした後に初めて見たコードが載った。取得ごと・利用者ごとに1件にまとめる（コードごとではない）。ONにする前から一覧にあったコードと、サーバーが最初に取得した一覧のコードは送らない。Webhookにもアプリにも届かなかったとき（Webhookが2xx以外を返したときを含む）は次の取得でもう一度対象になる（`codes/announce.rs`） | 「新しい交換コードが{件数}件あります」「{ゲーム}: {コード} ({報酬})」と公式の交換ページのURLを最大10件、残りは「ほか{件数}件」 | ON（UIDごとのモードが既定OFFなので、それが受け取りの選択） | 設定 › コード（`/settings/codes`。このタブは第3波で追加するので、それまでのアプリはダッシュボードを開く） |
| `code_redeemed` | モードが `auto` のUID、または利用者が入力したコードについて、1回の引き換えの実行でHoYoLABが引き換え済み（retcode 0）と答えたコードがあった。実行ごと・利用者ごとに1件にまとめる。届かなくても再送しない（台帳が記録、`codes/redeem.rs`） | 「交換コードを{件数}件引き換えました」「{ゲーム} UID {uid}: {コード} ({報酬})」を最大10件、残りは「ほか{件数}件」 | ON | 設定 › コード（`/settings/codes`） |
| `code_action_required` | 引き換えでHoYoLABがCookieの無効（`cookie_invalid`）またはCAPTCHA（`captcha_required`）と答え、その利用者の引き換えを止めた。止まるたびに1件 | 「交換コードの自動引き換えを止めました」と理由（Cookieが使えない：`cookie_token_v2` を含むCookieを登録し直す／保存した `stoken` もHoYoverseに拒まれた：HoYoverseへのログインをやり直すかCookieを登録し直す／CAPTCHAが必要：HoYoLABで確認してから「今すぐ引き換え」）。`stoken` からの再発行で送り直しが通ったときは止めず、届かない。再開するまで送らない | ON | 設定 › コード（`/settings/codes`） |
| `test` | 設定 › 通知の「テスト送信」、またはアプリの「サーバーからテスト通知を送る」 | 「テスト通知」「AHDからの通知を受け取れます。」 | — | 設定 › 通知 |

ゲームの状態による通知（`resource_*`・`expeditions_done`・`transformer_ready`・`daily_unfinished`・`weekly_unfinished`）は、HoYoLAB連携が `verified` で、表示中かつ検出済みのゲームアカウントが対象です。この取得は、Webhook・アプリのいずれかがあるユーザーだけに行います。サーバー（`notifications/worker.rs`）は1分ごとに次のように評価します。

- **定期の取得**：最後に取得を試みた時刻（成功・失敗のどちらでも）から15分たつと取り直します。失敗が続いても、HoYoLABへの取得は15分に1回です。
- **確認の取得**：前回の取得の予測（`resin_full_at`・`stamina_full_at`）で、警告時間に入る時刻または上限の時刻を過ぎたら、15分を待たず、状態のTTL（`STATUS_CACHE_TTL_MINUTES`）も無視して、次の評価（1分以内）で取り直します（`Games::confirm_for_owner`）。予測の時刻がまだ先なら、追加の取得はしません。
- **確認の取得の間隔**：確認の取得が失敗した、または状態が古いまま（`action_required`・非公開の記録の待機中など）だったとき、あるいは成功しても予測がまた1分以内に条件に入ると答えたときは、次の確認の取得まで1分・2分・4分・8分と倍に待ち、15分で頭打ちにします。成功して予測が1分より先になれば元に戻します（この記録はメモリだけに持ち、再起動では消えます。そのときは1回早く取り直すだけです）。`action_required`、非公開の記録の待機、Cookieの失効（連携が `verified` でない）、利用者ごとの操作のロックは、通常の取得と同じく守ります。
- **評価する状態**：最後の取得に成功した状態だけを、その取得の時刻の値として評価します（予測した時刻を過ぎても、取得したときの値のまま）。予測の時刻を過ぎて確認の取得を待っている（間隔をあけている）状態も評価しません。取得に失敗した、または古いまま返された状態（`stale`）では、どの通知も送らず、重複排除のキーも消しません（再び通知できるようにもしない）。次に取得に成功したときに、条件を満たしていれば送ります。デイリーと週間の通知も同じで、時刻は評価した時点の時計で決めます。

アプリでは、上の表のとおり通知を扱う画面を開きます。

## 3. 管理者専用の通知（除外）

管理者チャンネルのWebhookだけに送られ、受信者は管理者チャンネル（サーバーに1つ）です。個人の受信箱には送られません。アプリは管理者機能を持たない（[android-changes.md](android-changes.md) 3節）ため、移植していません。管理者は引き続き管理者設定のWebhookで受け取れます。

| 種類 | 発生条件 | 内容 | 除外の理由 |
| --- | --- | --- | --- |
| `user_attention` | いずれかのユーザーのログインボーナス実行が失敗・停止・結果不明・追加確認必要で終わった | 「ユーザーの対応が必要です」「{ユーザー名}: ログインボーナスの結果確認が必要です」 | 管理者専用（本人には `reward_failed` が届く） |
| `worker_stalled` | 報酬ワーカーが一定時間（15分単位）動いていない | 「自動受け取りの処理が止まっています」 | 管理者専用（サーバー運用の通知） |
| `deletion_stuck` | ユーザー削除の要求から1時間以上たっても完了していない | 「ユーザー削除が完了していません」 | 管理者専用 |
| `admin_sign_in_failed`（設定名 `sign_in_failed`） | いずれかのユーザーでパスワードが一致しなかった | 「ログインに失敗しました」「{ユーザー名}のパスワードが一致しませんでした。」 | 管理者専用（本人には `sign_in_failed` が届く） |
| `admin_signed_in`（設定名 `signed_in`） | いずれかのユーザーがログインした | 「ログインがありました」「{ユーザー名}が{方式}でログインしました。」 | 管理者専用（本人には `signed_in` が届く） |
| `test`（管理者） | 管理者設定の「テスト送信」 | 「テスト通知」 | 管理者専用 |

## 4. アプリでの受け取り方

### サーバー側（`src/dashboard/notifications/app.rs`）

- アプリは、通知をONにしたときに `POST /api/v1/me/notifications/app-devices` で端末を登録します（1ユーザー10台まで）。応答は端末IDと、読み始める位置（登録前の通知は届けない）です。
- `Notifier::deliver` は、Webhookへ送るのと同じ箇所で、同じ通知を登録済みの端末があるユーザーの受信箱（`app_notifications`）へ入れます。文面は通知設定の言語で作り、重複排除キーをタグとして保存します。発生条件と重複排除はWebhookと同じ処理を通り、送り先だけを種類ごとの選択で分けます：Webhookは `events`、受信箱は `app_events` がONのとき。どちらもOFFなら送らず、記録もしません（後でONにすれば、条件が続いている通知は届きます）。どちらかで送った通知は、同じキーではもう一方にも送りません。
- 選択の保存：`GET /api/v1/me/notifications` は `events`（Webhook）と `app_events`（アプリ）を、2節の11種類すべてについて返します。`PUT` の `app_events` は省略できます。省略すると保存済みの値を残し、初めての保存では `events` と同じ値にします（v1.5.0までのクライアントはアプリの選択を送らないため）。未知の種類や管理者専用の種類はエラーです。UIでは、アプリの通知設定の表（種類ごとに「この端末」と「Webhook」）が両方を送り、web版は `events` だけを送ります。
- マイグレーション `m20261028_000011_app_notification_events` は `notification_settings.app_events`（jsonb、既定 `{}`）を追加し、既存の行には `events` をコピーします（それまでアプリはWebhookの選択に従っていたため、受け取る通知は変わりません）。downで列を削除します。
- アプリは `GET /api/v1/me/notifications/app-devices/{id}/inbox?after={位置}` で新しい通知を読みます（1回50件まで）。読むたびに端末の最終確認時刻を更新します。`cookie_invalid` と `code_action_required` の項目には、読んだ時点の連携を直す手段 `remedy`（`hoyoverse_login`：保存した `stoken` もHoYoverseに拒まれた、`cookie`：Cookieが使えない、直っていれば `null`）が付きます。画面は文面を解析せず、この値でボタン（HoYoverseに再ログイン）を選びます。
- 受信箱の通知は3日、30日間読みに来ない端末は削除します（毎時の保守処理）。通知をOFFにすると `DELETE /api/v1/me/notifications/app-devices/{id}` で登録を消します。
- アプリ終了中でも確実に通知を届けるため、UnifiedPush（公式connector 3.0.0＋組み込みFCMディストリビュータ 3.0.0。利用者が選んだ外部ディストリビュータも維持）と端末スコープBearerトークン（`ahdd_…`）を使います（`src/dashboard/notifications/push.rs`、`src/dashboard/auth/device_tokens.rs`）：
  - `POST /api/v1/me/notifications/app-devices`（または既存端末のアップグレード用 `POST …/app-devices/{id}/token`）が32バイト乱数の `ahdd_…` を1回だけ返し、サーバーはSHA-256ハッシュのみを `app_devices.token_hash` に保存します。`Bearer ahdd_…` は自端末の `/push`・`/inbox` と読み取り専用のウィジェット状態取得にのみ許可されます。
  - アプリはエンドポイントとWeb Push鍵（`p256dh`・`auth`）を `SharedPreferences` に `pending_endpoint` として同期保存し、即時ジョブ `AhdSyncJob` で `PUT /api/v1/me/notifications/app-devices/{id}/push` へ送信します（オフライン／VPN外では指数バックオフで再試行）。
  - 受信箱に通知を入れた直後に、RFC 8291（aes128gcm）で暗号化した直接ペイロード（タイトル・本文・subject・チャンネル・遷移先・`dismiss` フラグ。HoYoLAB retcodeは一切含まない）を `Urgency: high`、`TTL`（通常 `86400`／消去・テスト `3600`）、`Topic`（subjectのSHA-256 base64url 32文字）で送信します。`Outcome::Clear` で条件が解消したときは無音の `dismiss: true` を送り、Androidの通知シェードから古い通知を自動消去します。
  - `404`/`410`/`401`/`403` のみ購読を解除し、`413`/`400` では購読を維持して `push_error` に記録します。新規通知の到着時は古い失敗バックオフをバイパスします。同期テスト用の `POST /api/v1/me/notifications/app-devices/{id}/test` は `{delivered_to_fcm, push_state, error}` を返します。
  - 端末の無効化・パスワード再発行・削除要求では、プッシュ購読と `token_hash` の両方を失効します。
  - `/metrics` の `ahd_app_devices{delivery="push|poll"}` と `ahd_app_push_requests_total{outcome="sent|gone|failed"}` で状態を見られます。

### アプリ側

- `AhdInbox`（`dashboard-ui/android/MainActivity.kt`）が、アプリ専用領域に保存したセッションCookieで受信箱を読み、Androidの通知として表示します。JobSchedulerで15分ごと（ネットワーク接続時、アプリを閉じていても、再起動後も）に読み、アプリの表示中は1分ごとと、アプリに戻ったときにも読みます。
- 通知の表示・タップは端末通知と同じ仕組みです。チャンネル「ゲームの状態」を使い、タップするとアプリを前面に出して、2節の表の画面を開きます。同じタグの通知は置き換えます。
- 通知の許可：「この端末に通知する」をONにしたとき、Android 13以降で許可がなければ `POST_NOTIFICATIONS` を求めます。拒否された場合は警告と「通知を許可する」「端末の通知設定を開く」を表示します。
- 樹脂・開拓力の上限（`resource_full`）は、サーバーの通知だけで届きます。アプリは端末内で予測しません（2.2.2までは予測していたため、ゲーム内で使った後でも、前に読み込んだ予測時刻に通知が出ることがありました）。2.2.2までが予約した上限の通知は、更新時（`MY_PACKAGE_REPLACED`）と次の予定の送信で取り消し、アラームが残っていても表示しません。
- アプリの予測通知（洞天宝銭の上限、派遣、参量物質変化器。[android-changes.md](android-changes.md) 5.2節）は残しています。同じ状態について、予測通知とサーバーの通知の両方が2時間以内に届いた場合は、後から来たほうを表示しません（タグ「ゲームアカウント:種類」が一致するもの）。`resource_full` にはこの規則を使わず、サーバーの通知は毎回表示します（重複はサーバーが防ぎます）。
- ログアウトやセッションの失効で、端末の受信を止めます。サーバー側の登録は30日後に消えます。別のユーザーでログインすると、そのユーザーで登録し直します。
- UnifiedPush（`dashboard-ui/android/kotlin/AhdPush.kt`）：「UnifiedPushですぐに受け取る」をONにすると、配信アプリに登録し（AND_3。Android 14以降は送信元の共有、それ以前はPendingIntentで自分を名乗る）、届いたエンドポイントをサーバーへ送ります。プッシュを受け取ると、自分の鍵で復号できて `{"type":"inbox"}` のときだけ、上と同じ `AhdInbox.poll` で受信箱を読みます。読む位置（cursor）とタグで重複を防ぐので、プッシュとポーリングの両方で同じ通知が2回表示されることはありません。配信アプリが入っていない場合や登録に失敗した場合はその旨を表示し、15分ごとの確認だけで受け取ります。ログアウトでは、セッションがあるうちにサーバーの購読を消します。

## 5. 検証

- `src/dashboard/notifications/worker_tests.rs`（隔離したPostgreSQL）
  - 1回の評価で、個人の通知10種類（`test` 以外）がすべて受信箱に入り、そのタグの集合がWebhookの配信記録（`notification_log`）と一致すること。文面・タグ・開く画面。2回目の評価では増えないこと。
  - 既定の選択（`reward_claimed`・`signed_in` はOFF）に従い、端末を登録していないユーザーには入らないこと。
  - アプリの選択がWebhookの選択と独立していること（Webhookがすべて OFF でもアプリがONなら全種類が入る、種類ごとに1つだけONにするとその種類だけが入る、アプリがすべてOFFなら入らない、`cookie_invalid` もアプリだけOFFにできる）。
  - 予測時刻を過ぎた状態では確認の取得だけを行い、その取得で使われていた（上限未満）なら何も送らないこと、上限なら `resource_full` を1回だけ送ること、予測時刻が先なら取得しないこと、`action_required` なら取得も評価もしないこと、確認の取得の失敗が1・2・4分の間隔で続き、その間は送らず重複排除のキーも消さず、次の成功で送ること。定期の取得の失敗は15分待つこと。
- `src/dashboard/notifications/conditions.rs`：取得の時刻で評価し、予測だけでは送らないこと、確認する時刻（警告時間に入る時刻、上限の時刻）。`src/dashboard/games/service_tests.rs`：確認の取得がTTLを無視して取り直し、`action_required` と非公開の記録の待機は守ること。
- `src/dashboard/notifications/channel_tests.rs`：`app_events` の既定値、初回保存でのコピー、`events` と別に保存されること、省略時に残ること、管理者専用・未知の種類の拒否。
- `src/dashboard/db/tests.rs`：マイグレーションが既存の `events` をコピーし、downで列を消すこと。
  - `cookie_invalid` がCookieの版ごとに1回だけ入ること。
  - 端末の所有者の確認、10台の上限、登録解除、テスト送信、古い通知と端末の削除。
- `src/dashboard/http/tests/notifications.rs`：Cookie認証での登録（Originが必要）・テスト送信・受信箱の読み取り（GETはOrigin不要）・解除。プッシュの購読：VAPID公開鍵、URLと鍵の検査、封をした保存（平文が残らない）、他のユーザーの端末は404、削除、端末の登録解除で消えること。
- `src/dashboard/notifications/push_tests.rs`：RFC 8291 付録Aの値での暗号化、VAPIDの署名、購読の検査、ローカルのモックのプッシュサーバー（201/404/410/500）への送信（ヘッダー、アプリ側での復号、内容を含まないこと、404/410と開けない購読の削除、件数）、利用者ごとの全削除。`auth/accounts_tests.rs`・`auth/deletion_tests.rs`：無効化と削除の要求で購読が消えること。
- `dashboard-ui/android/test/AhdPushCryptoTest.kt`：アプリ側の復号をRFC 8291 付録Aで確認し、改ざん・別の鍵を拒否すること。`dashboard-ui/src/mobile/push.rs`：状態ごとの表示。
- `src/dashboard/notifications/app.rs`：種類ごとの開く画面。`dashboard-ui/src/mobile/inbox.rs`：登録・継続・解除の判断。`dashboard-ui/src/app/navigation.rs`：通知の行き先から画面への対応。
- エミュレータ（API 34）での手動確認：`resource_full`・`daily_unfinished`（アプリ表示中）、`sign_in_failed`・`reward_failed`・`cookie_invalid`（アプリを前面に出していない状態で定期ジョブから表示）、タップで開く画面、通知の許可の要求、OFF/ONでの登録解除と再登録。結果は [android-changes.md](android-changes.md) 5.3節にあります。

## 6. web版への影響と後続作業

- web版のWebhook以外の通知（Web Push）は削除しました。サーバーは配信時と「テスト送信」でWebhookとアプリの受信箱だけに送ります。テスト送信の応答は `{webhook, app}` です。
- 削除したもの：`notifications/push.rs`、テーブル `push_subscriptions`（マイグレーション `m20261028_000010_remove_web_push` で削除。downで元に戻せる）、`assets/push-sw.js`、`PushCard`、`POST/DELETE /me/notifications/push`、`GET /me/notifications` の `push_public_key`・`push_subscriptions`。
- 残したもの：通知の評価（`worker.rs`・`conditions.rs`・`messages.rs`）、`notification_settings`、`app.rs` と `/me/notifications/app-devices`（アプリが使う）、Webhook（個人・管理者）。
- 管理者専用の通知（3節）は、もともと管理者チャンネルのWebhookだけに送られていたので、そのまま残しました。Web Pushには送られていなかったため、管理者が受け取れなくなる通知はありません。
- v1.4.0のアプリは `GET /me/notifications` の `push_subscriptions` を必須として読むため、このサーバーでは「通知」ページのWebhook設定を読み込めません。アプリをv1.5.0へ更新してください（端末の予測通知は影響を受けません）。
