# 認証と共通リクエスト

[HoYoLAB API 調査の入口](../hoyolab-api.md)へ戻る。

## Cookie

海外版の読み取りAPIおよびログインボーナスで、まず次のv2 Cookieを使う。

| Cookie名 | 役割 |
| --- | --- |
| `ltuid_v2` | HoYoLABアカウントID |
| `ltoken_v2` | HoYoLABログイン認証トークン |

ローカルの `.env` にはCookieヘッダー全体を保存する。

```dotenv
HOYOLAB_COOKIE="ltuid_v2=<HoYoLAB UID>; ltoken_v2=<認証トークン>"
```

`.env` はGit管理しない。Cookieの実値を出力・共有しないこと。

この2項目の案内は既存ゲームAPIクライアントの入力形式であり、Dashboardの所有UID証明やaccount identity APIの最小条件を実証したものではない。`getUserAccountInfoByLToken`の公開参照実装は`ltmid_v2`を含む3項目を送るが、MIDの必須性・tokenと返却UIDの拘束は未確認。[通常利用の承認と実証の限界](../plans/AttOsHoYoDashboard.md#2-通常利用の承認と実証の限界)を参照し、Cookie内の`ltuid_v2`だけを本人確認に使わない。

### 互換Cookieと任意Cookie

[`src/hoyolab/client/mod.rs`](../../src/hoyolab/client/mod.rs) は、旧形式の `ltuid` / `ltoken` も認識する。`account_id_v2`（または旧形式の `account_id`）は、対応する`ltuid`がない場合の検証用フォールバックであり、コードが生成・追加するものではない。

`HOYOLAB_COOKIE` に含まれる `cookie_token_v2`、`account_mid_v2`、`ltmid_v2`、`stoken` などは文字列全体の一部として送られるが、このプロジェクトの読み取りAPIとログインボーナスでは必須とはしていない。

### 交換コード用のCookie（Dashboard）

交換コードの引き換え（[交換コードの引き換え](code-redemption.md)）は `ltoken_v2` ではなく `cookie_token_v2` を使う（genshin.py の `requires_cookie_token`。hoyolab-auto は `cookie_token_v2`・`account_id_v2`・`account_mid_v2` だけを送る。`cookie_token_v2` は他の項目より先に使えなくなることがある：[寿命](code-redemption.md#cookie_token_v2-の寿命未確認)）。Dashboardは新しく登録されたCookieに `cookie_token_v2` があれば、次の条件で `ltoken_v2`・`ltuid_v2`・`ltmid_v2` と一緒に暗号化して保存する。

- 同じHoYoLABアカウントの `account_id_v2` が必須で、`ltuid_v2`（本人確認で検証するUID）と一致しなければ登録を拒む（ない・重複も拒む）。拘束の確認はこのUIDの一致だけで、`cookie_token_v2` 自体がそのアカウントのものかをHoYoLABに問い合わせる読み取りAPIは使っていない（引き換え時にHoYoLABが判断する。未確認）。
- 保存形式は従来の正規化したヘッダーの後ろに `cookie_token_v2=…; account_id_v2=…[; account_mid_v2=…]` を足したもの。`account_mid_v2` には貼り付けたCookieの `account_mid_v2` を入れ、ない（使えない）ときだけ `ltmid_v2` と同じMIDを入れる。これを含まない保存済みCookieもそのまま復号できる。
- 読み取りとログインボーナスの要求には `cookie_token_v2` を送らず、引き換えの要求には `cookie_token_v2`・`account_id_v2`・`account_mid_v2` だけを送る。
- 旧形式の `cookie_token`（v1）は保存しない。APIは保存の有無を真偽値（`redemption_credentials`）でだけ返す。
- `cookie_token_v2` のないCookieに更新すると、そのUIDの交換コードの自動引き換え（`auto`）は通知のみ（`notify`）に戻る。Cookieの型は参照実装の [cookie.py](https://github.com/seriaati/genshin.py/blob/ab289440508ef81a9672a198a53b9a31f9365c4a/genshin/models/auth/cookie.py) も参照すること。

### トークンの再発行用の `stoken`（Dashboard）

Dashboardは新しく登録されたCookieに `stoken`（v2）があれば、同じアカウントの `mid` とともに同じ暗号文に保存し、HoYoLABがトークンを拒否したときにだけ、それから新しい `ltoken_v2` と `cookie_token_v2` を発行してもらう（HoYoverseの `POST https://sg-public-api.hoyoverse.com/account/ma-passport/token/getBySToken`）。受け付ける条件、送る値、本人確認、`stoken` が拒否されたときの扱いと根拠は [`stoken.md`](stoken.md)。

- `stoken` はブラウザの hoyolab.com のCookieにはない（HoYoverseのアプリ用パスワードログインで得る）。他で得た `stoken` と `mid` の貼り付け（`PUT /me/hoyolab/stoken`）か、AHD自身のHoYoverseログイン（連携タブ）で保存する。2026-12-05 に本番のアカウントで、ログイン（メール認証の分岐）・発行したトークンでの本人確認・拒否された読み取りからの再発行を1回ずつ確かめた（[`stoken.md` の「本番での観測」](stoken.md#本番での観測)）。
- 読み取り・ログインボーナス・引き換えの要求には `stoken` を送らない。再発行の要求にだけ `stoken`・`mid`・アカウントのIDとMIDを送る（`x-rpc-app_id` と app login の DS はこの要求だけ）。
- APIは真偽値（`renewal_credentials`・`renewal_rejected`）だけを返す。

## すべての対象リクエストに送るヘッダー

| ヘッダー | 値 | 備考 |
| --- | --- | --- |
| `Cookie` | `HOYOLAB_COOKIE` の値全体 | 値を加工せず送る |
| `User-Agent` | `HOYOLAB_USER_AGENT`、未設定時はテストの既定値 | ブラウザ相当の値 |

Cookieヘッダーの設定箇所は [`src/hoyolab/client/mod.rs`](../../src/hoyolab/client/mod.rs) である。

## DSと`x-rpc-*`ヘッダー

ゲームアカウント一覧とゲームレコードでは、上記に加えて次を送る。

| ヘッダー | 値 |
| --- | --- |
| `DS` | リクエストごとに生成 |
| `x-rpc-app_version` | `1.5.0` |
| `x-rpc-client_type` | `5` |
| `x-rpc-language` | `ja-jp` |
| `x-rpc-lang` | `ja-jp` |

海外版で使う`DS`の形式は次の通り。

```text
<Unix秒>,<ランダム英字6文字>,<MD5値>
```

`MD5値`は、次の文字列をMD5にした値である。

```text
salt=6s25p5ox5y14umn1p61aqyyvbvvl3lrt&t=<Unix秒>&r=<ランダム英字6文字>
```

これはパスワードのハッシュではなく、APIが求めるリクエスト識別値である。実装の根拠は [genshin.py の `ds.py`](https://github.com/seriaati/genshin.py/blob/ab289440508ef81a9672a198a53b9a31f9365c4a/genshin/utility/ds.py)。HTTPヘッダー名は大文字・小文字を区別しないため、`DS`と`ds`は同じヘッダーとして扱われる。

> ログインボーナスの海外版エンドポイントはこのDSセットを使用しない。必要ヘッダーは[ログインボーナス](daily-checkin.md)を参照。

## このプロジェクトが送らない値

読み取りテストは、以下を送らない。

```text
x-rpc-device_id
x-rpc-device_fp
x-rpc-app_id
x-rpc-game_biz
x-rpc-risky
x-rpc-aigis
x-rpc-verify
x-rpc-challenge
x-rpc-seccode
x-rpc-validate
```

これらはパスワードログイン、ゲームログイン、Geetestなど別のフローで使われる値である（`x-rpc-app_id` はトークンの再発行の要求だけが送る：[`stoken.md`](stoken.md)）。ログインボーナス受け取り時に追加認証（Geetest）が求められた場合は、APIレスポンスを処理して別途対応が必要になる。
