use axum::{extract::State, routing::get, Json, Router};
use crate::{auth::AuthUser, dto::ModelDto, error::ApiError, AppState};

pub fn router() -> Router<AppState> {
    Router::new().route("/models", get(list_models))
}

/// The models the app offers. The catalogue lives in the database so it can be
/// extended without touching the desktop app.
async fn list_models(
    State(state): State<AppState>,
    _user: AuthUser,
) -> Result<Json<Vec<ModelDto>>, ApiError> {
    let rows = sqlx::query_as::<_, (String, String, Option<i32>)>(
        "SELECT id, display_name, context_window FROM models ORDER BY display_name",
    )
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|(id, display_name, context_window)| ModelDto {
                id,
                display_name,
                context_window,
            })
            .collect(),
    ))
}
