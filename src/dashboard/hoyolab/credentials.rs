//! HoYoLAB credential interface; Cookie claims are not ownership proof.
mod crypto;
mod parser;

const MAX_COOKIE_LEN: usize = 8192;
const KEY_LEN: usize = 32;

#[derive(Clone)]
pub(in crate::dashboard) struct Credentials {
    /// The ltoken pair (and MID) every read and the daily check-in use.
    header: String,
    claimed_uid: String,
    /// `cookie_token_v2=…; account_id_v2=…[; account_mid_v2=…]`, sent only to the code
    /// redemption endpoints; absent for Cookies registered without it.
    redemption: Option<String>,
    /// The `stoken` (v2) and MID that mint fresh tokens after a rejection; sent only to the
    /// renewal endpoint and never shown.
    renewal: Option<Renewal>,
}

/// An `stoken` (v2) with the MID of the same account.
#[derive(Clone)]
struct Renewal {
    stoken: String,
    mid: String,
}

impl Credentials {
    pub(in crate::dashboard) fn as_str(&self) -> &str {
        &self.header
    }

    // This is only the UID claimed inside the Cookie. It is not ownership proof.
    pub(in crate::dashboard) fn claimed_uid(&self) -> &str {
        &self.claimed_uid
    }

    /// The Cookie header for code redemption, when the Cookie carries it.
    pub(in crate::dashboard) fn redemption(&self) -> Option<&str> {
        self.redemption.as_deref()
    }

    /// Whether the credentials carry an `stoken` that can renew them.
    pub(in crate::dashboard) fn has_renewal(&self) -> bool {
        self.renewal.is_some()
    }

    /// What the renewal endpoint needs, when the credentials carry an `stoken`.
    pub(in crate::dashboard) fn renewal_credentials(
        &self,
    ) -> Option<attoshoyodashboard::hoyolab::RenewalCredentials<'_>> {
        self.renewal
            .as_ref()
            .map(|renewal| attoshoyodashboard::hoyolab::RenewalCredentials {
                stoken: &renewal.stoken,
                mid: &renewal.mid,
                account_id: &self.claimed_uid,
            })
    }

    /// The same credentials without the `stoken` (after HoYoverse refused it).
    pub(in crate::dashboard) fn without_renewal(&self) -> Self {
        Self {
            renewal: None,
            ..self.clone()
        }
    }

    /// Whether `other` holds the same ltoken and redemption tokens (the renewal's
    /// stale-token check; the `stoken` itself is not compared).
    pub(in crate::dashboard) fn same_tokens(&self, other: &Self) -> bool {
        self.header == other.header && self.redemption == other.redemption
    }

    /// What is sealed: the ltoken header, then the redemption credentials and the `stoken`
    /// if any. Parsing it again yields the same credentials, so older blobs without them
    /// still open.
    fn sealed_text(&self) -> String {
        let mut text = self.header.clone();
        if let Some(redemption) = &self.redemption {
            text.push_str("; ");
            text.push_str(redemption);
        }
        if let Some(renewal) = &self.renewal {
            text.push_str("; stoken=");
            text.push_str(&renewal.stoken);
            text.push_str("; mid=");
            text.push_str(&renewal.mid);
        }
        text
    }
}

pub(in crate::dashboard) struct CookieKey([u8; KEY_LEN]);
