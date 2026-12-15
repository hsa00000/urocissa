use super::auth_utils::my_decode_token;
use super::guard_hash::{RenewHashToken, TimestampGuardModified, renew_hash_token};
use super::guard_share::GuardShare;
use super::guard_timestamp::{RenewTimestampToken, renew_timestamp_token};
use super::{VALIDATION, VALIDATION_ALLOW_EXPIRED};
use crate::public::structure::album::{ResolvedShare, Share};
use crate::public::structure::config::{APP_CONFIG, AppConfig};
use crate::router::ErrorKind;
use crate::router::claims::{Claims, claims_hash::ClaimsHash, claims_timestamp::ClaimsTimestamp};
use rocket::serde::json::Json;
use std::sync::RwLock;

fn setup() {
    APP_CONFIG.get_or_init(|| {
        let mut config = AppConfig::default();
        config.private.auth_key = Some("legacy-fixture-key".into());
        RwLock::new(config)
    });
}

fn share() -> ResolvedShare {
    ResolvedShare::new(
        "album".parse().unwrap(),
        Some("Summer".into()),
        Share {
            show_metadata: true,
            ..Share::default()
        },
    )
}

#[test]
fn accepts_admin_share_and_legacy_hs256_tokens() {
    setup();
    // Fixed HS256 wire format used before the migration, expires 2100-01-01.
    let legacy = concat!(
        "eyJ0eXAiOiJKV1QiLCJhbGciOiJIUzI1NiJ9.",
        "eyJyb2xlIjoiYWRtaW4iLCJleHAiOjQxMDI0NDQ4MDB9.",
        "F0sJG6aSOIi55Q-8ft-bZ3pk11gR5iUdHO2Z9q3VacY"
    );
    for token in [legacy.to_owned(), Claims::new_admin().encode().unwrap()] {
        assert!(
            my_decode_token::<Claims>(&token, &VALIDATION)
                .unwrap()
                .is_admin()
        );
    }
    let token = Claims::new_share(share()).encode().unwrap();
    let decoded = my_decode_token::<Claims>(&token, &VALIDATION).unwrap();
    assert_eq!(decoded.get_share(), Some(share()));
}

#[test]
fn rejects_wrong_keys_and_modified_signatures_even_during_renewal() {
    setup();
    let claims = Claims::new_admin();
    let wrong = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &claims,
        &jsonwebtoken::EncodingKey::from_secret(b"another-key").unwrap(),
    )
    .unwrap();
    let mut modified = claims.encode().unwrap();
    let start = modified.rfind('.').unwrap() + 1;
    let replacement = if modified.as_bytes()[start] == b'A' {
        "B"
    } else {
        "A"
    };
    modified.replace_range(start..=start, replacement);
    for token in [wrong, modified] {
        for validation in [&*VALIDATION, &*VALIDATION_ALLOW_EXPIRED] {
            assert!(my_decode_token::<Claims>(&token, validation).is_err());
        }
    }
}

#[rocket::async_test]
async fn renewal_preserves_share_and_hash_permissions_and_checks_timestamp() {
    setup();
    let mut timestamp = ClaimsTimestamp::new(Some(share()), 42);
    timestamp.exp = 1;
    let token = timestamp.encode().unwrap();
    assert!(my_decode_token::<ClaimsTimestamp>(&token, &VALIDATION).is_err());
    let response = renew_timestamp_token(
        Ok(GuardShare {
            claims: Claims::new_admin(),
        }),
        Json(RenewTimestampToken { token }),
    )
    .await
    .unwrap();
    let renewed = my_decode_token::<ClaimsTimestamp>(&response.token, &VALIDATION).unwrap();
    assert_eq!(renewed.timestamp, 42);
    assert_eq!(renewed.resolved_share_opt, Some(share()));

    let mut hash = ClaimsHash::new("a".repeat(64).parse().unwrap(), 42, false);
    hash.exp = 1;
    let expired = hash.encode().unwrap();
    assert!(my_decode_token::<ClaimsHash>(&expired, &VALIDATION).is_err());
    let renew = |timestamp_decoded| {
        renew_hash_token(
            TimestampGuardModified { timestamp_decoded },
            Json(RenewHashToken {
                expired_hash_token: expired.clone(),
            }),
        )
    };
    assert!(matches!(renew(43).await.unwrap_err().kind, ErrorKind::Auth));
    let response = renew(42).await.unwrap();
    let renewed = my_decode_token::<ClaimsHash>(&response.token, &VALIDATION).unwrap();
    assert_eq!(renewed.timestamp, hash.timestamp);
    assert_eq!(renewed.hash, hash.hash);
    assert!(!renewed.allow_original);
}
