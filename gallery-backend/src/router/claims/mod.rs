#[allow(clippy::module_inception)]
pub mod claims;
pub mod claims_hash;
pub mod claims_timestamp;

#[allow(unused_imports)]
pub use claims::{Claims, Role};

use crate::public::error::ResultExt;
use crate::public::structure::config::APP_CONFIG;
use crate::router::{AppError, AppResult, ErrorKind};
use jsonwebtoken::{EncodingKey, Header, encode};
use serde::Serialize;

pub(super) fn secret_key() -> AppResult<Vec<u8>> {
    let config = APP_CONFIG
        .get()
        .ok_or_else(|| AppError::new(ErrorKind::Internal, "Configuration unavailable"))?
        .read()
        .map_err(|_| AppError::new(ErrorKind::Internal, "Configuration lock poisoned"))?;
    Ok(config.get_jwt_secret_key())
}

fn sign(claims: &impl Serialize) -> AppResult<String> {
    sign_with_key(claims, &secret_key()?)
}

fn sign_with_key(claims: &impl Serialize, secret: &[u8]) -> AppResult<String> {
    let key = EncodingKey::from_secret(secret)
        .or_raise(|| (ErrorKind::Internal, "Invalid JWT signing key"))?;
    encode(&Header::default(), claims, &key)
        .or_raise(|| (ErrorKind::Internal, "Failed to generate token"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn empty_signing_key_returns_an_internal_error() {
        let error = super::sign_with_key(&super::Claims::new_admin(), b"").unwrap_err();
        assert!(matches!(error.kind, super::ErrorKind::Internal));
    }
}
