use axum::{extract::State, routing::post, Json, Router};
use crate::{dto::*, error::ApiError, AppState};

pub fn router() -> Router<AppState> {
    Router::new().route("/auth/login", post(login))
}

/// Exchanges a username and password for the user record. The desktop app
/// keeps the credential in memory and sends it as Basic auth from then on.
async fn login(
    State(state): State<AppState>,
    Json(request): Json<LoginRequest>,
) -> Result<Json<UserDto>, ApiError> {
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT id, password FROM users WHERE username = $1")
            .bind(&request.username)
            .fetch_optional(&state.pool)
            .await?;

    match row {
        Some((id, password)) if password == request.password => Ok(Json(UserDto {
            id,
            username: request.username,
        })),
        _ => Err(ApiError::Unauthorized),
    }
}
