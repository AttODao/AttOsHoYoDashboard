# `stoken` と トークンの再発行

AHD は、HoYoLAB の連携に `stoken`（v2）と `mid` を保存でき、HoYoLAB がトークンを拒否したときにだけ、それから新しい `ltoken_v2` と `cookie_token_v2` を発行してもらう（第1波、2026-12）。この文書は、その要求の根拠にした公開ソースと、AHD の決めごとをまとめる。AHD 自身の HoYoverse ログイン（`stoken` の取得）は第2波で加わる。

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
