pub mod auth;
pub mod config;
pub mod dto;
pub mod envfile;
pub mod error;
pub mod routes;

use axum::Router;
use sqlx::PgPool;

/// Shared state handed to every route handler.
#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
}

pub async fn run() -> anyhow::Result<()> {
    let config = config::Config::from_env()?;

    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(8)
        .connect(&config.database_url)
        .await?;

    // Creates tables inside the existing database; never creates a database.
    sqlx::migrate!("./migrations").run(&pool).await?;

    let app = Router::new()
        .merge(routes::auth::router())
        .merge(routes::models::router())
        .merge(routes::conversations::router())
        .with_state(AppState { pool });

    let listener = tokio::net::TcpListener::bind(&config.bind_addr).await?;
    println!("agent-demo server listening on {}", config.bind_addr);

    axum::serve(listener, app).await?;
    Ok(())
}
