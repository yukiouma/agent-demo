//! Exercises the whole desktop-app path without the GUI: sign in, open a
//! conversation, send a message, run the agent, save its reply, then read the
//! branch back.
//!
//!     cargo run -p agent-demo --example end_to_end -- "What is 2+3? Use the sum tool."

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use agent_demo_lib::agent::EventSink;
use agent_demo_lib::client::ServerClient;
use agent_demo_lib::commands::run_turn;
use agent_demo_lib::config::Config;
use agent_demo_lib::events::AgentEvent;
use agent_demo_lib::state::AppState;
use server::config::Config as ServerConfig;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv::dotenv().ok();

    let config = Config::from_env()?;
    let server = ServerClient::new(config.server_url.clone());
    let state = AppState::new(config, server);

    // The server owns the database, and the catalogue is in it.
    let database_url = ServerConfig::from_env()?.database_url;

    println!("server: {}", state.config.server_url);

    let user = state
        .server
        .login("demo", "000000")
        .await
        .map_err(|error| anyhow::anyhow!("login failed: {error}"))?;
    println!("signed in as {}\n", user.username);

    let models = state.server.list_models().await?;
    println!("models: {}", models.len());
    for model in &models {
        println!("  - {}", model.display_name);
    }

    let conversation = state
        .server
        .create_conversation(Some("End to end check".to_string()), None, None)
        .await?;
    println!("\nconversation: {}", conversation.id);

    // A conversation created without a prompt holds the default one, not a
    // blank prompt. The prompt is the conversation's system turn.
    let detail = state.server.get_conversation(&conversation.id).await?;

    let system_turn = detail
        .path
        .iter()
        .find(|turn| turn.role == "system")
        .expect("the conversation has a system turn");

    let system_prompt = system_turn
        .parts
        .iter()
        .filter(|part| part.kind == "text")
        .filter_map(|part| part.text.clone())
        .collect::<Vec<_>>()
        .join("\n");

    println!("system prompt: {system_prompt:?}");
    if system_prompt != "You are a helpful assistant" {
        anyhow::bail!("expected the default system prompt, got {system_prompt:?}");
    }

    if system_turn.parent_turn_id.is_some() {
        anyhow::bail!("the system turn is not the root of the tree");
    }

    let prompt = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "What is 2+3? Use the sum tool.".to_string());

    let sink: EventSink = Arc::new(|event| match event {
        AgentEvent::ReasoningDelta { text } => eprint!("[thinking] {text}"),
        AgentEvent::TextDelta { text } => print!("{text}"),
        AgentEvent::ToolCall {
            tool_name, input, ..
        } => eprintln!("\n[tool] {tool_name} {input}"),
        AgentEvent::ToolResult {
            output,
            is_error,
            ..
        } => eprintln!("[result] {output} (is_error={is_error})"),
        AgentEvent::Error { message } => eprintln!("[error] {message}"),
        _ => {}
    });

    println!("\n--- run ---");
    run_turn(
        &state,
        conversation.id.clone(),
        None,
        prompt,
        uuid::Uuid::new_v4().to_string(),
        sink,
    )
    .await
    .map_err(|error| anyhow::anyhow!("run failed: {error}"))?;

    println!("\n\n--- stored ---");
    let detail = state.server.get_conversation(&conversation.id).await?;

    println!("title: {}", detail.conversation.title);
    println!("leaf:  {:?}", detail.conversation.current_leaf_turn_id);
    println!("path:  {} turns", detail.path.len());

    for turn in &detail.path {
        println!("\n  {} ({})", turn.role, turn.id);
        for part in &turn.parts {
            let body = part
                .text
                .clone()
                .or_else(|| part.data.as_ref().map(|data| data.to_string()))
                .unwrap_or_default();
            println!("    {:<12} {}", part.kind, body);
        }
    }

    // The first message of a conversation cannot be forked: the branch point
    // would be the system turn, which is a setting rather than something
    // shown in the transcript, so there would be no way back.
    let first_user_turn = detail
        .path
        .iter()
        .find(|turn| turn.role == "user")
        .map(|turn| turn.id.clone())
        .expect("the conversation has a user turn");

    println!("\n\n--- forking the first message ---");

    match state
        .server
        .post_fork(
            &conversation.id,
            &first_user_turn,
            "not this one",
            &uuid::Uuid::new_v4().to_string(),
        )
        .await
    {
        Ok(_) => anyhow::bail!("forking the first message was accepted"),
        Err(error) => println!("forking the first message: refused — {error}"),
    }

    // A second question, so that there is a message to fork.
    println!("\n\n--- second message ---");

    let second_sink: EventSink = Arc::new(|event| match event {
        AgentEvent::TextDelta { text } => print!("{text}"),
        AgentEvent::ToolCall { tool_name, .. } => eprintln!("[tool] {tool_name}"),
        AgentEvent::Error { message } => eprintln!("[error] {message}"),
        _ => {}
    });

    run_turn(
        &state,
        conversation.id.clone(),
        None,
        "And what is 2 minus 1?".to_string(),
        uuid::Uuid::new_v4().to_string(),
        second_sink,
    )
    .await
    .map_err(|error| anyhow::anyhow!("second run failed: {error}"))?;

    // Fork from the second message: the new turn takes its place, so it
    // shares everything above it and the original turn and its reply leave
    // the branch.
    let after_second = state.server.get_conversation(&conversation.id).await?;

    let fork_from = after_second
        .path
        .iter()
        .filter(|turn| turn.role == "user")
        .nth(1)
        .map(|turn| turn.id.clone())
        .expect("the conversation has a second user turn");

    println!("\n\n--- forking from {fork_from} ---");

    let fork_sink: EventSink = Arc::new(|event| match event {
        AgentEvent::TextDelta { text } => print!("{text}"),
        AgentEvent::ToolCall { tool_name, .. } => eprintln!("[tool] {tool_name}"),
        AgentEvent::Error { message } => eprintln!("[error] {message}"),
        _ => {}
    });

    run_turn(
        &state,
        conversation.id.clone(),
        Some(fork_from.clone()),
        "Now do it the other way round: subtract 3 from 2.".to_string(),
        uuid::Uuid::new_v4().to_string(),
        fork_sink,
    )
    .await
    .map_err(|error| anyhow::anyhow!("fork failed: {error}"))?;

    let after = state.server.get_conversation(&conversation.id).await?;

    println!("\n\n--- the tree after the fork ---");
    for turn in &after.turns {
        println!(
            "  {:<7} parent={:<40} {}",
            turn.role,
            turn.parent_turn_id.as_deref().unwrap_or("-"),
            turn.id
        );
    }

    println!("\nactive path:");
    for turn in &after.path {
        println!("  {:<7} {}", turn.role, turn.id);
    }

    // A fork starts from something the user said, so forking from the agent's
    // reply is refused.
    let agent_turn = after
        .path
        .iter()
        .find(|turn| turn.role == "agent")
        .map(|turn| turn.id.clone())
        .expect("the conversation has an agent turn");

    match state
        .server
        .post_fork(
            &conversation.id,
            &agent_turn,
            "try that again",
            &uuid::Uuid::new_v4().to_string(),
        )
        .await
    {
        Ok(_) => anyhow::bail!("forking from an agent turn was accepted"),
        Err(error) => println!("\nfork from an agent turn: refused — {error}"),
    }

    // Deleting the conversation takes it out of the list and out of reach.
    let deleted_id = conversation.id.clone();
    state.server.delete_conversation(&deleted_id).await?;
    println!("\ndeleted {deleted_id}");

    match state.server.get_conversation(&deleted_id).await {
        Ok(_) => anyhow::bail!("the conversation was still readable after being deleted"),
        Err(error) => println!("the conversation is gone: {error}"),
    }

    // --- compaction ---------------------------------------------------------
    //
    // A branch is compacted when it no longer fits the model's context
    // window. The window belongs to the model, so the check lowers it for as
    // long as it runs: a conversation that would take a megabyte of text to
    // overflow a 262k window is not one an example can write.
    println!("\n\n--- compaction ---");

    let model_id = conversation.model_id.clone();
    let original_window = models
        .iter()
        .find(|model| model.id == model_id)
        .and_then(|model| model.context_window);

    set_context_window(&database_url, &model_id, Some(8_192)).await?;
    println!("window lowered to 8192");

    // The check runs in a block of its own, so that the window goes back to
    // what it was even when the check fails. A lowered window left behind
    // would make the next run of this example start from the wrong place.
    let check = async {
        let compacted = state
            .server
            .create_conversation(
                Some("Compaction check".to_string()),
                None,
                Some(model_id.clone()),
            )
            .await?;

        // The first message is long enough that the agent's reply to it, and
        // the message after that, no longer fit the window. The ones after
        // it are short, so that the branch crosses the line rather than
        // jumping over it: the app compacts what does not fit, and the
        // request it sends is legal either way.
        let mut messages = vec![message_of_length("The first question.", 9_600)];

        for index in 1..6 {
            messages.push(message_of_length(
                &format!("The question number {index}."),
                1_000,
            ));
        }

        // The user is told while the agent's view is being shortened, so the
        // notice opens and closes with the compaction itself.
        let notices_opened = Arc::new(AtomicUsize::new(0));
        let notices_closed = Arc::new(AtomicUsize::new(0));

        for (index, message) in messages.iter().enumerate() {
            println!("\n--- compaction run {} ---", index + 1);

            let opened = Arc::clone(&notices_opened);
            let closed = Arc::clone(&notices_closed);

            let compaction_sink: EventSink = Arc::new(move |event| match event {
                AgentEvent::CompactionStarted { attempt } => {
                    opened.fetch_add(1, Ordering::Relaxed);
                    eprintln!("[compacting the agent's view: {attempt:?}]")
                }
                AgentEvent::CompactionFinished => {
                    closed.fetch_add(1, Ordering::Relaxed);
                    eprintln!("[the agent's view is shortened]")
                }
                AgentEvent::TextDelta { text } => print!("{text}"),
                AgentEvent::Error { message } => eprintln!("[error] {message}"),
                _ => {}
            });

            run_turn(
                &state,
                compacted.id.clone(),
                None,
                message.clone(),
                uuid::Uuid::new_v4().to_string(),
                compaction_sink,
            )
            .await
            .map_err(|error| anyhow::anyhow!("compaction run failed: {error}"))?;

            // The branch is compacted as soon as it no longer fits, so there
            // is no need to keep talking to it.
            let compacted_already = state
                .server
                .get_conversation(&compacted.id)
                .await?
                .summaries
                .is_empty();

            if !compacted_already {
                break;
            }
        }

        let after_compaction = state.server.get_conversation(&compacted.id).await?;

        if after_compaction.summaries.is_empty() {
            anyhow::bail!("the branch was compacted, but no summary was written");
        }

        let summary = &after_compaction.summaries[0];

        println!("\nsummary of {} turns:", summary.upto_turn_id);
        println!("{}", summary.text);

        if !after_compaction.path.iter().any(|turn| turn.role == "agent") {
            anyhow::bail!("the agent did not answer after the branch was compacted");
        }

        // The user was told while it happened, and the notice was closed when
        // the compaction was over: a notice left open would claim the agent
        // was still summarising while it was answering.
        let opened = notices_opened.load(Ordering::Relaxed);
        let closed = notices_closed.load(Ordering::Relaxed);

        if opened == 0 {
            anyhow::bail!("the branch was compacted, but the user was never told");
        }

        if opened != closed {
            anyhow::bail!("{opened} compaction notices were opened and {closed} were closed");
        }

        // The turns a summary covers are still there: a summary is the
        // agent's view of them, not a replacement for them.
        if !after_compaction
            .path
            .iter()
            .any(|turn| turn.id == summary.upto_turn_id)
        {
            anyhow::bail!("the turn the summary covers is no longer in the branch");
        }

        state.server.delete_conversation(&compacted.id).await?;

        Ok::<(), anyhow::Error>(())
    }
    .await;

    // The window goes back to what it was.
    set_context_window(&database_url, &model_id, original_window).await?;
    println!("\nwindow restored to {original_window:?}");

    check?;

    Ok(())
}

/// A message of about the given number of characters.
///
/// The content does not matter: what matters is how much of the window it
/// takes up.
fn message_of_length(topic: &str, length: usize) -> String {
    let body = "Please explain in detail how the pieces of this fit together, \
                and why each of them matters. ";

    let mut message = format!("{topic} ");

    while message.len() < length {
        message.push_str(body);
    }

    message
}

/// Sets the model's context window.
///
/// The window is a per-model setting, and lowering it is how compaction is
/// exercised.
async fn set_context_window(
    database_url: &str,
    model_id: &str,
    window: Option<i32>,
) -> anyhow::Result<()> {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(database_url)
        .await?;

    sqlx::query("UPDATE models SET context_window = $2 WHERE id = $1")
        .bind(model_id)
        .bind(window)
        .execute(&pool)
        .await?;

    pool.close().await;

    Ok(())
}
