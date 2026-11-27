//! Exercises the whole desktop-app path without the GUI: sign in, open a
//! conversation, send a message, run the agent, save its reply, then read the
//! branch back.
//!
//!     cargo run -p agent-demo --example end_to_end -- "What is 2+3? Use the sum tool."

use std::sync::Arc;

use agent_demo_lib::agent::EventSink;
use agent_demo_lib::client::ServerClient;
use agent_demo_lib::commands::run_turn;
use agent_demo_lib::config::Config;
use agent_demo_lib::events::AgentEvent;
use agent_demo_lib::state::AppState;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv::dotenv().ok();

    let config = Config::from_env()?;
    let server = ServerClient::new(config.server_url.clone());
    let state = AppState::new(config, server);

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

    Ok(())
}
