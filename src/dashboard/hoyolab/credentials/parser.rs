//! Cookie parsing and normalization, without ownership verification.
use super::{Credentials, MAX_COOKIE_LEN, Renewal};
use crate::dashboard::error::{Error, Result};
use attoshoyodashboard::hoyolab::{LoginTokens, RenewedTokens};
use std::collections::{HashMap, HashSet};

#[cfg(test)]
mod tests;

impl Credentials {
    /// New user submissions need the full v2 bundle: whether upstream identity checks work
    /// without MID is unproven, so a Cookie lacking it is never accepted.
    pub(in crate::dashboard) fn parse_submitted(raw: &str) -> Result<Self> {
        let pairs = Pairs::parse(checked_header(raw)?);
        let token = parse_cookie_token(
            pairs
                .get("ltoken_v2")?
                .ok_or(Error::Invalid("Cookie header is missing ltoken_v2"))?,
        )?;
        let claimed_uid = parse_uid(
            pairs
                .get("ltuid_v2")?
                .ok_or(Error::Invalid("Cookie header is missing ltuid_v2"))?,
        )?;
        let mid = parse_cookie_token(
            pairs
                .get("ltmid_v2")?
                .ok_or(Error::Invalid("Cookie header is missing ltmid_v2"))?,
        )?;
        let redemption = redemption_part(&pairs, &claimed_uid, Some(mid))?;
        let renewal = renewal_part(&pairs, &claimed_uid, Some(mid))?;
        v2_credentials(token, claimed_uid, Some(mid), redemption, renewal)
    }

    /// Normalizes any supported family; stored Cookies saved before MID was required still open.
    pub(in crate::dashboard) fn parse(raw: &str) -> Result<Self> {
        let pairs = Pairs::parse(checked_header(raw)?);
        // A complete v2 pair is sufficient; every other cookie is optional context.
        if pairs.contains("ltoken_v2") && pairs.contains("ltuid_v2") {
            return build_v2(&pairs);
        }
        let has_legacy_token = pairs.contains("ltoken");
        let has_v2_token = pairs.contains("ltoken_v2");
        if has_legacy_token && has_v2_token {
            return Err(Error::Invalid(
                "Cookie header mixes HoYoLAB credential families",
            ));
        }
        if has_legacy_token {
            return build_legacy(&pairs);
        }
        if has_v2_token {
            return build_v2(&pairs);
        }
        Err(Error::Invalid(
            "Cookie header is missing HoYoLAB credentials",
        ))
    }

    /// The same credentials with a pasted `stoken` (v2) and its MID, replacing any stored
    /// one. The MID must be the stored ltoken pair's `ltmid_v2` (a stored Cookie without
    /// one cannot take an `stoken`): the claim names the linked account, and every renewal
    /// still checks the minted tokens against the verified UID upstream.
    pub(in crate::dashboard) fn with_stoken(&self, stoken: &str, mid: &str) -> Result<Self> {
        let stoken = parse_cookie_token(stoken.trim())?;
        if !stoken.starts_with("v2_") {
            return Err(Error::Invalid("stoken must be a v2 stoken"));
        }
        let mid = parse_cookie_token(mid.trim())?;
        if optional_mid(&Pairs::parse(&self.header)) != Some(mid) {
            return Err(Error::Mismatch(
                "the mid differs from ltmid_v2 of the linked Cookie",
            ));
        }
        let credentials = Self {
            renewal: Some(Renewal {
                stoken: stoken.to_owned(),
                mid: mid.to_owned(),
            }),
            ..self.clone()
        };
        if credentials.sealed_text().len() > MAX_COOKIE_LEN {
            return Err(Error::Invalid("stoken is too long"));
        }
        Ok(credentials)
    }

    /// The credentials after a renewal: the minted `ltoken_v2` and `cookie_token_v2` of the
    /// same account, with the `stoken` kept. Upstream values are checked like a Cookie's.
    pub(in crate::dashboard) fn renewed(&self, tokens: &RenewedTokens) -> Result<Self> {
        let renewal = self.renewal.clone().ok_or(Error::Internal)?;
        minted(self.claimed_uid.clone(), renewal, tokens)
    }

    /// The credentials a HoYoverse login yields: its `stoken` and MID, and the tokens
    /// minted from them, all claiming the login's account ID. The claim is not proof: the
    /// caller verifies the minted ltoken upstream like a pasted Cookie.
    pub(in crate::dashboard) fn from_login(
        login: &LoginTokens,
        tokens: &RenewedTokens,
    ) -> Result<Self> {
        let stoken = parse_cookie_token(&login.stoken)?;
        if !stoken.starts_with("v2_") {
            return Err(Error::Invalid("HoYoverse login did not return a v2 stoken"));
        }
        let renewal = Renewal {
            stoken: stoken.to_owned(),
            mid: parse_cookie_token(&login.mid)?.to_owned(),
        };
        minted(parse_uid(&login.aid)?, renewal, tokens)
    }
}

/// The ltoken pair and redemption credentials from minted tokens, with the `stoken`.
fn minted(claimed_uid: String, renewal: Renewal, tokens: &RenewedTokens) -> Result<Credentials> {
    let ltoken = parse_cookie_token(&tokens.ltoken_v2)?;
    let cookie_token = parse_cookie_token(&tokens.cookie_token_v2)?;
    let mid = renewal.mid.clone();
    let redemption = format!(
        "cookie_token_v2={cookie_token}; account_id_v2={claimed_uid}; account_mid_v2={mid}"
    );
    v2_credentials(
        ltoken,
        claimed_uid,
        Some(&mid),
        Some(redemption),
        Some(renewal),
    )
}

fn checked_header(raw: &str) -> Result<&str> {
    let raw = strip_header_name(raw.trim());
    if raw.is_empty() || raw.len() > MAX_COOKIE_LEN {
        return Err(Error::Invalid("Cookie header must contain 1 to 8192 bytes"));
    }
    if !raw.is_ascii()
        || raw
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte == 0x7f)
    {
        return Err(Error::Invalid("Cookie header must be printable ASCII"));
    }
    Ok(raw)
}

const COOKIE_HEADER_NAME: &str = "cookie:";

/// Accepts a pasted `Cookie: ...` request-header line as well as its bare value.
fn strip_header_name(raw: &str) -> &str {
    match raw.split_at_checked(COOKIE_HEADER_NAME.len()) {
        Some((name, value)) if name.eq_ignore_ascii_case(COOKIE_HEADER_NAME) => value.trim_start(),
        _ => raw,
    }
}

/// Non-empty cookies by name. Repeated names are kept aside and fail only when read.
struct Pairs<'a> {
    values: HashMap<&'a str, &'a str>,
    duplicates: HashSet<&'a str>,
}

impl<'a> Pairs<'a> {
    /// Browser header copies may contain empty, valueless, or unrelated malformed elements;
    /// none of them can carry credentials, so they are skipped.
    fn parse(raw: &'a str) -> Self {
        let mut pairs = Self {
            values: HashMap::new(),
            duplicates: HashSet::new(),
        };
        for part in raw.split(';') {
            let Some((name, value)) = part.trim_matches(' ').split_once('=') else {
                continue;
            };
            if value.is_empty() || name.is_empty() || !name.bytes().all(is_cookie_name_byte) {
                continue;
            }
            if pairs.values.insert(name, value).is_some() {
                pairs.duplicates.insert(name);
            }
        }
        pairs
    }

    fn contains(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    fn get(&self, name: &str) -> Result<Option<&'a str>> {
        if self.duplicates.contains(name) {
            return Err(Error::Invalid("Cookie header contains duplicate names"));
        }
        Ok(self.values.get(name).copied())
    }
}

fn build_legacy(pairs: &Pairs) -> Result<Credentials> {
    let token = parse_cookie_token(pairs.get("ltoken")?.ok_or(Error::Invalid(
        "Cookie header is missing HoYoLAB credentials",
    ))?)?;
    let claimed_uid = resolve_uid_aliases(pairs, &["ltuid", "account_id"])?;
    reject_conflicting_uid_aliases(pairs, &claimed_uid, &["ltuid", "account_id"])?;
    let header = format!("ltoken={token}; ltuid={claimed_uid}");
    Ok(Credentials {
        header,
        claimed_uid,
        redemption: None,
        renewal: None,
    })
}

fn build_v2(pairs: &Pairs) -> Result<Credentials> {
    let token = parse_cookie_token(pairs.get("ltoken_v2")?.ok_or(Error::Invalid(
        "Cookie header is missing HoYoLAB credentials",
    ))?)?;
    let claimed_uid = match pairs.get("ltuid_v2")? {
        Some(uid) => parse_uid(uid)?,
        None => {
            let uid = resolve_uid_aliases(pairs, &["account_id_v2"])?;
            reject_conflicting_uid_aliases(pairs, &uid, &["account_id_v2"])?;
            uid
        }
    };
    let mid = optional_mid(pairs);
    let redemption = redemption_part(pairs, &claimed_uid, mid)?;
    let renewal = renewal_part(pairs, &claimed_uid, mid)?;
    v2_credentials(token, claimed_uid, mid, redemption, renewal)
}

fn v2_credentials(
    token: &str,
    claimed_uid: String,
    mid: Option<&str>,
    redemption: Option<String>,
    renewal: Option<Renewal>,
) -> Result<Credentials> {
    let mut header = format!("ltoken_v2={token}; ltuid_v2={claimed_uid}");
    if let Some(mid) = mid {
        header.push_str("; ltmid_v2=");
        header.push_str(mid);
    }
    let credentials = Credentials {
        header,
        claimed_uid,
        redemption,
        renewal,
    };
    // The sealed form must open again, so it stays within the submitted size limit.
    if credentials.sealed_text().len() > MAX_COOKIE_LEN {
        return Err(Error::Invalid("Cookie header must contain 1 to 8192 bytes"));
    }
    Ok(credentials)
}

/// The redemption credentials (`cookie_token_v2` with its `account_id_v2`), when present.
/// They must name the same HoYoLAB account as the ltoken pair, whose UID is the one the
/// identity check verifies: a `cookie_token_v2` without `account_id_v2`, or with another
/// account's, is refused rather than dropped. The Cookie's own `account_mid_v2` is sent as
/// it was submitted (genshin.py sends the whole Cookie, hoyolab-auto this very cookie); the
/// ltoken pair's MID stands in only when it is missing or unusable. Legacy `cookie_token`
/// (v1) is never kept.
fn redemption_part(pairs: &Pairs, claimed_uid: &str, mid: Option<&str>) -> Result<Option<String>> {
    let Some(token) = pairs.get("cookie_token_v2")? else {
        return Ok(None);
    };
    let token = parse_cookie_token(token)?;
    let account = parse_uid(pairs.get("account_id_v2")?.ok_or(Error::Invalid(
        "Cookie header has cookie_token_v2 without account_id_v2",
    ))?)?;
    if account != claimed_uid {
        return Err(Error::Invalid(
            "Cookie header contains conflicting UID aliases",
        ));
    }
    let mid = pairs
        .get("account_mid_v2")?
        .and_then(|value| parse_cookie_token(value).ok())
        .or(mid);
    let mut header = format!("cookie_token_v2={token}; account_id_v2={account}");
    if let Some(mid) = mid {
        header.push_str("; account_mid_v2=");
        header.push_str(mid);
    }
    Ok(Some(header))
}

/// The `stoken` (v2) that renews the tokens, with its MID, when present. `stoken` is the
/// name genshin.py and hoyolab-auto use; `stoken_v2` occurs in neither and is ignored like
/// any unrelated cookie. It must name the same HoYoLAB account as the ltoken pair: `stuid`,
/// `account_id_v2` and `ltuid_v2`, where present, must all be the claimed UID, otherwise
/// the Cookie is refused (as for `cookie_token_v2`). Its MID is `mid` (the renewal
/// endpoint's name), else the ltoken pair's MID, else `account_mid_v2`; `mid` must agree
/// with the ltoken pair's. Only a v2 `stoken` (`v2_…`) mints v2 tokens. The claim is not
/// proof: every renewal checks the minted tokens against the verified UID upstream.
fn renewal_part(
    pairs: &Pairs,
    claimed_uid: &str,
    header_mid: Option<&str>,
) -> Result<Option<Renewal>> {
    let Some(stoken) = pairs.get("stoken")? else {
        return Ok(None);
    };
    let stoken = parse_cookie_token(stoken)?;
    if !stoken.starts_with("v2_") {
        return Err(Error::Invalid("Cookie header stoken must be a v2 stoken"));
    }
    for alias in ["stuid", "account_id_v2", "ltuid_v2"] {
        if let Some(value) = pairs.get(alias)?
            && parse_uid(value)? != claimed_uid
        {
            return Err(Error::Invalid(
                "Cookie header contains conflicting UID aliases",
            ));
        }
    }
    let explicit = pairs.get("mid")?.map(parse_cookie_token).transpose()?;
    let mid = match (explicit, header_mid) {
        (Some(mid), Some(header)) if mid != header => {
            return Err(Error::Invalid("Cookie header contains conflicting MIDs"));
        }
        (Some(mid), _) => Some(mid),
        (None, header) => header.or_else(|| {
            pairs
                .get("account_mid_v2")
                .ok()
                .flatten()
                .and_then(|value| parse_cookie_token(value).ok())
        }),
    };
    let mid = mid.ok_or(Error::Invalid("Cookie header has stoken without mid"))?;
    Ok(Some(Renewal {
        stoken: stoken.to_owned(),
        mid: mid.to_owned(),
    }))
}

fn resolve_uid_aliases(pairs: &Pairs, aliases: &[&str]) -> Result<String> {
    let mut uid = None;
    for alias in aliases {
        if let Some(value) = pairs.get(alias)? {
            let parsed = parse_uid(value)?;
            if uid.as_deref().is_some_and(|uid| uid != parsed) {
                return Err(Error::Invalid(
                    "Cookie header contains conflicting UID aliases",
                ));
            }
            uid = Some(parsed);
        }
    }
    uid.ok_or(Error::Invalid("Cookie header is missing HoYoLAB UID"))
}

fn reject_conflicting_uid_aliases(
    pairs: &Pairs,
    selected_uid: &str,
    selected_aliases: &[&str],
) -> Result<()> {
    for alias in [
        "ltuid",
        "account_id",
        "ltuid_v2",
        "account_id_v2",
        "stuid",
        "stuid_v2",
    ] {
        if selected_aliases.contains(&alias) {
            continue;
        }
        if let Some(value) = pairs.get(alias)? {
            let parsed = parse_uid(value)?;
            if parsed != selected_uid {
                return Err(Error::Invalid(
                    "Cookie header contains conflicting UID aliases",
                ));
            }
        }
    }
    Ok(())
}

/// MID is optional context, so an unusable value is dropped rather than blocking the token.
fn optional_mid<'a>(pairs: &Pairs<'a>) -> Option<&'a str> {
    ["ltmid_v2", "account_mid_v2"]
        .into_iter()
        .find_map(|alias| {
            let value = pairs.get(alias).ok()??;
            parse_cookie_token(value).ok()
        })
}

fn parse_uid(value: &str) -> Result<String> {
    reject_placeholder(value)?;
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Error::Invalid(
            "HoYoLAB UID must be a positive decimal integer",
        ));
    }
    let uid: u64 = value
        .parse()
        .map_err(|_| Error::Invalid("HoYoLAB UID must be a positive decimal integer"))?;
    if uid == 0 {
        return Err(Error::Invalid(
            "HoYoLAB UID must be a positive decimal integer",
        ));
    }
    Ok(uid.to_string())
}

fn parse_cookie_token(value: &str) -> Result<&str> {
    reject_placeholder(value)?;
    if value.is_empty() || !value.bytes().all(is_cookie_value_token_byte) {
        return Err(Error::Invalid(
            "HoYoLAB Cookie token contains invalid characters",
        ));
    }
    Ok(value)
}

fn reject_placeholder(value: &str) -> Result<()> {
    if value.starts_with("YOUR_") || value.contains("...") {
        return Err(Error::Invalid(
            "HoYoLAB Cookie contains a placeholder value",
        ));
    }
    Ok(())
}

fn is_cookie_name_byte(byte: u8) -> bool {
    matches!(
        byte,
        b'!' | b'#'
            | b'$'
            | b'%'
            | b'&'
            | b'\''
            | b'*'
            | b'+'
            | b'-'
            | b'.'
            | b'^'
            | b'_'
            | b'`'
            | b'|'
            | b'~'
            | b'0'..=b'9'
            | b'A'..=b'Z'
            | b'a'..=b'z'
    )
}

fn is_cookie_value_token_byte(byte: u8) -> bool {
    byte.is_ascii_graphic() && !matches!(byte, b';' | b'"' | b',' | b'\\')
}
