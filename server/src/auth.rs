use axum::{
    extract::FromRequestParts,
    http::{header, request::Parts},
};
use base64::{engine::general_purpose::STANDARD, Engine};

use crate::{error::ApiError, AppState};

/// The authenticated user, extracted from an HTTP Basic `Authorization` header.
#[derive(Clone, Debug)]
pub struct AuthUser {
    pub id: String,
    #[allow(dead_code)]
    pub username: String,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let credentials = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .ok_or(ApiError::Unauthorized)?;

        let encoded = credentials
            .strip_prefix("Basic ")
            .ok_or(ApiError::Unauthorized)?;

        let decoded = STANDARD
            .decode(encoded)
            .map_err(|_| ApiError::Unauthorized)?;
        let decoded = String::from_utf8(decoded).map_err(|_| ApiError::Unauthorized)?;

        let (username, password) = decoded
            .split_once(':')
            .ok_or(ApiError::Unauthorized)?;

        // The password is stored and compared in plain text: this is a demo.
        let row: Option<(String, String)> =
            sqlx::query_as("SELECT id, password FROM users WHERE username = $1")
                .bind(username)
                .fetch_optional(&state.pool)
                .await?;

        let (id, stored) = row.ok_or(ApiError::Unauthorized)?;
        if stored != password {
            return Err(ApiError::Unauthorized);
        }

        Ok(AuthUser {
            id,
            username: username.to_string(),
        })
    }
}
