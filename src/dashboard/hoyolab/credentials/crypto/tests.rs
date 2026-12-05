use super::*;

const LEGACY_TOKEN: &str = "fake.legacy-token_ABC-123==";

#[test]
fn opens_existing_v1_storage_format() {
    // Synthetic fixture generated independently with Node's AES-256-GCM.
    // Pin the old version/nonce/ciphertext/tag layout and exact owner/UID AAD.
    let blob = [
        1, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 75, 241, 235, 255, 219, 158, 252, 7, 193, 9, 174,
        22, 138, 143, 196, 190, 183, 201, 78, 135, 91, 133, 146, 174, 48, 239, 4, 229, 248, 69, 51,
        73, 238, 216, 220, 227, 142, 38, 95, 121, 27, 142, 145, 36, 248, 208, 30, 207, 130, 59,
        169, 254, 18, 251, 139, 20, 48, 218, 55, 206,
    ];
    let owner = Uuid::from_u128(0x00000000_0000_4000_8000_000000000001);
    let cookie = test_key(7).open(owner, Some("42"), &blob).unwrap();
    assert_eq!(cookie.as_str(), format!("ltoken={LEGACY_TOKEN}; ltuid=42"));
    assert_eq!(cookie.claimed_uid(), "42");
}

#[test]
fn cookie_key_requires_exact_ascii_hex() {
    let key =
        CookieKey::from_hex("000102030405060708090a0b0c0d0e0f101112131415161718191A1B1C1D1E1F")
            .expect("parse mixed-case key");
    assert_eq!(
        key.0,
        [
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
            24, 25, 26, 27, 28, 29, 30, 31,
        ]
    );

    for raw in [
        "0",
        "000102030405060708090a0b0c0d0e0f101112131415161718191A1B1C1D1E",
        "000102030405060708090a0b0c0d0e0f101112131415161718191A1B1C1D1E1G",
        "000102030405060708090a0b0c0d0e0f101112131415161718191A1B1C1D1é",
    ] {
        assert!(matches!(CookieKey::from_hex(raw), Err(Error::Invalid(_))));
    }
}

#[test]
fn seal_uses_random_nonces_and_roundtrips_with_bound_context() {
    let key = test_key(7);
    let owner = Uuid::new_v4();
    let cookie = Credentials::parse(&format!("ltoken={LEGACY_TOKEN}; ltuid=42")).unwrap();

    let first = key.seal(owner, Some("42"), &cookie).expect("first seal");
    let second = key.seal(owner, Some("42"), &cookie).expect("second seal");
    assert_ne!(first, second);
    assert_eq!(first[0], VERSION);
    assert_eq!(second[0], VERSION);
    assert_ne!(&first[1..1 + NONCE_LEN], &second[1..1 + NONCE_LEN]);
    assert_eq!(first.len(), 1 + NONCE_LEN + cookie.as_str().len() + TAG_LEN);

    for blob in [&first, &second] {
        let opened = key
            .open(owner, Some("42"), blob)
            .expect("open sealed Cookie");
        assert_eq!(opened.as_str(), cookie.as_str());
        assert_eq!(opened.claimed_uid(), "42");
    }
}

#[test]
fn open_rejects_wrong_key_owner_verified_uid_version_and_short_blobs() {
    let key = test_key(1);
    let wrong_key = test_key(2);
    let owner = Uuid::new_v4();
    let cookie = Credentials::parse(&format!("ltoken={LEGACY_TOKEN}; ltuid=42")).unwrap();
    let blob = key.seal(owner, Some("42"), &cookie).unwrap();

    assert_internal(wrong_key.open(owner, Some("42"), &blob));
    assert_internal(key.open(Uuid::new_v4(), Some("42"), &blob));
    assert_internal(key.open(owner, Some("43"), &blob));
    assert_internal(key.open(owner, None, &blob));

    let mut wrong_version = blob.clone();
    wrong_version[0] = VERSION + 1;
    assert_internal(key.open(owner, Some("42"), &wrong_version));

    for len in [0, 1, 1 + NONCE_LEN + TAG_LEN] {
        assert_internal(key.open(owner, Some("42"), &blob[..len]));
    }
}

#[test]
fn open_rejects_nonce_ciphertext_and_tag_tampering() {
    let key = test_key(3);
    let owner = Uuid::new_v4();
    let cookie = Credentials::parse(&format!("ltoken={LEGACY_TOKEN}; ltuid=42")).unwrap();
    let blob = key.seal(owner, Some("42"), &cookie).unwrap();

    for index in [1, 1 + NONCE_LEN, blob.len() - 1] {
        let mut tampered = blob.clone();
        tampered[index] ^= 0x55;
        assert_internal(key.open(owner, Some("42"), &tampered));
    }
}

#[test]
fn open_rejects_decrypted_bad_utf8_and_invalid_cookie_plaintext() {
    let key = test_key(4);
    let owner = Uuid::new_v4();

    let bad_utf8 = seal_plaintext(&key, owner, None, b"\xff");
    assert_internal(key.open(owner, None, &bad_utf8));

    let invalid_cookie = seal_plaintext(&key, owner, None, b"ltoken=bad token; ltuid=1");
    assert_internal(key.open(owner, None, &invalid_cookie));
}

#[test]
fn verified_uid_and_plaintext_claim_must_match_without_promoting_pending_claims() {
    let key = test_key(5);
    let owner = Uuid::new_v4();
    let cookie = Credentials::parse("ltuid_v2=43; ltoken_v2=synthetic").unwrap();
    assert_internal(key.seal(owner, Some("42"), &cookie));
    let inconsistent = seal_plaintext(&key, owner, Some("42"), cookie.as_str().as_bytes());
    assert_internal(key.open(owner, Some("42"), &inconsistent));
    let pending = key.seal(owner, None, &cookie).unwrap();
    assert_eq!(key.open(owner, None, &pending).unwrap().claimed_uid(), "43");
}

fn test_key(byte: u8) -> CookieKey {
    CookieKey([byte; KEY_LEN])
}

fn seal_plaintext(
    key: &CookieKey,
    owner: Uuid,
    verified_uid: Option<&str>,
    plaintext: &[u8],
) -> Vec<u8> {
    let nonce = [9; NONCE_LEN];
    let aad = build_aad(owner, verified_uid);
    let mut tag = [0; TAG_LEN];
    let ciphertext = encrypt_aead(
        Cipher::aes_256_gcm(),
        &key.0,
        Some(&nonce),
        &aad,
        plaintext,
        &mut tag,
    )
    .expect("encrypt test plaintext");
    let mut blob = Vec::new();
    blob.push(VERSION);
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ciphertext);
    blob.extend_from_slice(&tag);
    blob
}

fn assert_internal<T>(result: Result<T>) {
    assert!(matches!(result, Err(Error::Internal)));
}

#[test]
fn derived_subkeys_are_purpose_separated_and_match_hmac_sha256() {
    let key = test_key(7);
    let a = key.derive(b"purpose-a").unwrap();
    // Independently computed HMAC-SHA256(key = [7; 32], "purpose-a").
    let expected = "43ffd12b83af0078b1ad50cc67500d55f033f7bd8ea33696ee246c36e7a946eb";
    let hex: String = a.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(hex, expected);
    assert_eq!(a, key.derive(b"purpose-a").unwrap());
    assert_ne!(a, key.derive(b"purpose-b").unwrap());
    assert_ne!(a, test_key(8).derive(b"purpose-a").unwrap());
    assert_ne!(a.as_slice(), key.0.as_slice());
}

#[test]
fn redemption_credentials_are_sealed_with_the_same_binding_and_old_blobs_still_open() {
    let key = test_key(7);
    let owner = Uuid::new_v4();
    let cookie = Credentials::parse(
        "ltoken_v2=fake-v2; ltuid_v2=42; ltmid_v2=mid_1; cookie_token_v2=fake-cookie-token; account_id_v2=42",
    )
    .unwrap();
    let blob = key.seal(owner, Some("42"), &cookie).unwrap();
    let opened = key.open(owner, Some("42"), &blob).unwrap();
    assert_eq!(
        opened.as_str(),
        "ltoken_v2=fake-v2; ltuid_v2=42; ltmid_v2=mid_1"
    );
    assert_eq!(
        opened.redemption(),
        Some("cookie_token_v2=fake-cookie-token; account_id_v2=42; account_mid_v2=mid_1")
    );
    // The owner/UID binding covers the redemption credentials too.
    assert!(key.open(Uuid::new_v4(), Some("42"), &blob).is_err());
    assert!(key.open(owner, Some("43"), &blob).is_err());
    assert!(key.open(owner, None, &blob).is_err());
    // A blob sealed before redemption credentials existed opens without them.
    let plain = Credentials::parse("ltoken_v2=fake-v2; ltuid_v2=42; ltmid_v2=mid_1").unwrap();
    let old = key.seal(owner, Some("42"), &plain).unwrap();
    assert_eq!(
        key.open(owner, Some("42"), &old).unwrap().redemption(),
        None
    );
}

#[test]
fn an_stoken_is_sealed_with_the_same_binding_and_older_blobs_open_without_it() {
    let key = test_key(7);
    let owner = Uuid::new_v4();
    let cookie = Credentials::parse_submitted(
        "ltoken_v2=fake-v2; ltuid_v2=42; ltmid_v2=mid_1; cookie_token_v2=fake-cookie-token; account_id_v2=42; stoken=v2_fake-stoken; mid=mid_1",
    )
    .unwrap();
    let blob = key.seal(owner, Some("42"), &cookie).unwrap();
    let opened = key.open(owner, Some("42"), &blob).unwrap();
    assert!(opened.same_tokens(&cookie));
    let renewal = opened.renewal_credentials().unwrap();
    assert_eq!((renewal.stoken, renewal.mid), ("v2_fake-stoken", "mid_1"));
    // The plaintext stoken is not in the blob, and the binding covers it.
    assert!(!blob.windows(14).any(|window| window == b"v2_fake-stoken"));
    assert!(key.open(Uuid::new_v4(), Some("42"), &blob).is_err());
    assert!(key.open(owner, Some("43"), &blob).is_err());
    assert!(key.open(owner, None, &blob).is_err());
    // A blob sealed before stokens existed opens without one.
    let plain = Credentials::parse("ltoken_v2=fake-v2; ltuid_v2=42; ltmid_v2=mid_1").unwrap();
    let old = key.seal(owner, Some("42"), &plain).unwrap();
    assert!(!key.open(owner, Some("42"), &old).unwrap().has_renewal());
}
