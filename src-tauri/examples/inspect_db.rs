//! Prints the conversations, their turns and their summaries with the times
//! they were written, so that what the app did can be read back.
//!
//! The times are the point: a summary written between a user turn and the
//! agent's answer to it is a compaction that happened during that run.
//!
//!     cargo run -p agent-demo --example inspect_db

use anyhow::Result;
use sqlx::postgres::PgPoolOptions;
use sqlx::Row;

#[tokio::main]
async fn main() -> Result<()> {
    dotenv::dotenv().ok();

    let url = std::env::var("DATABASE_URL")?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await?;

    let conversations = sqlx::query(
        "SELECT id, title, model_id, created_at FROM conversations ORDER BY created_at DESC",
    )
    .fetch_all(&pool)
    .await?;

    for conversation in conversations {
        let id: String = conversation.get("id");
        let title: String = conversation.get("title");
        let created: chrono::DateTime<chrono::Utc> = conversation.get("created_at");

        println!("\n=== {title} ({id}) ===");
        println!("conversation created at {created}");

        let turns = sqlx::query(
            "SELECT id, role, created_at FROM turns WHERE conversation_id = $1 ORDER BY created_at",
        )
        .bind(&id)
        .fetch_all(&pool)
        .await?;

        for turn in turns {
            let turn_id: String = turn.get("id");
            let role: String = turn.get("role");
            let at: chrono::DateTime<chrono::Utc> = turn.get("created_at");
            println!("  turn  {at}  {role:<6} {turn_id}");
        }

        let summaries = sqlx::query(
            "SELECT upto_turn_id, created_at, length(text) AS size FROM summaries \
             WHERE conversation_id = $1 ORDER BY created_at",
        )
        .bind(&id)
        .fetch_all(&pool)
        .await?;

        for summary in summaries {
            let upto: String = summary.get("upto_turn_id");
            let at: chrono::DateTime<chrono::Utc> = summary.get("created_at");
            let size: i32 = summary.get("size");
            println!("  SUMMARY {at}  covers through {upto}  ({size} chars)");
        }
    }

    Ok(())
}
