use log::warn;
use rocket::Request;
use rocket::http::Status;
use rocket::request::{FromRequest, Outcome};
use rocket::serde::json::Json;
use serde::{Deserialize, Serialize};

use crate::public::error::{AppError, ErrorKind, ResultExt};
use crate::router::claims::claims_timestamp::ClaimsTimestamp;
use crate::router::fairing::VALIDATION;
use crate::router::{AppResult, GuardError, GuardResult}; // Import AppError stuff

use super::VALIDATION_ALLOW_EXPIRED;
use super::auth_utils::{extract_bearer_token, my_decode_token};
use super::guard_share::GuardShare;

pub struct GuardTimestamp {
    pub claims: ClaimsTimestamp,
}

#[rocket::async_trait]
impl<'r> FromRequest<'r> for GuardTimestamp {
    type Error = GuardError;

    async fn from_request(req: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        let token = match extract_bearer_token(req) {
            Ok(token) => token,
            Err(err) => {
                return Outcome::Error((
                    Status::Unauthorized,
                    AppError::from_err(ErrorKind::Auth, err),
                ));
            }
        };

        let claims: ClaimsTimestamp = match my_decode_token(token, &VALIDATION) {
            Ok(claims) => claims,
            Err(err) => {
                return Outcome::Error((
                    Status::Unauthorized,
                    AppError::from_err(ErrorKind::Auth, err),
                ));
            }
        };

        let maybe_timestamp = req.uri().query().and_then(|query| {
            query
                .segments()
                .find(|(key, _)| *key == "timestamp")
                .and_then(|(_, value)| value.parse::<i64>().ok())
        });

        let Some(query_timestamp) = maybe_timestamp else {
            return Outcome::Error((
                Status::Unauthorized,
                AppError::new(
                    ErrorKind::Auth,
                    "No valid 'timestamp' parameter found in the query",
                ),
            ));
        };

        if query_timestamp != claims.timestamp {
            warn!(
                "Timestamp does not match; received: {}; expected: {}",
                query_timestamp, claims.timestamp
            );
            return Outcome::Error((
                Status::Unauthorized,
                AppError::new(ErrorKind::Auth, "Timestamp mismatch"),
            ));
        }

        Outcome::Success(GuardTimestamp { claims })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenewTimestampToken {
    pub token: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenewTimestampTokenReturn {
    pub token: String,
}

#[post(
    "/post/renew-timestamp-token",
    format = "json",
    data = "<token_request>"
)]
pub async fn renew_timestamp_token(
    auth: GuardResult<GuardShare>,
    token_request: Json<RenewTimestampToken>,
) -> AppResult<Json<RenewTimestampTokenReturn>> {
    let _ = auth?;
    tokio::task::spawn_blocking(move || {
        let token = token_request.into_inner().token;
        let claims = my_decode_token::<ClaimsTimestamp>(&token, &VALIDATION_ALLOW_EXPIRED)
            .map_err(|_| AppError::new(ErrorKind::Auth, "Unauthorized: Invalid token"))?;
        let new_claims = ClaimsTimestamp::new(claims.resolved_share_opt, claims.timestamp);
        let new_token = new_claims.encode()?;

        Ok(Json(RenewTimestampTokenReturn { token: new_token }))
    })
    .await
    .or_raise(|| (ErrorKind::Internal, "Failed to join blocking task"))?
}
