//! Drives the agent loop against the configured model and prints what it does.
//!
//!     cargo run -p agent-demo --example agent_smoke -- "What is 2+3? Use the sum tool."

use std::sync::Arc;

use agent_demo_lib::agent::{run_agent, EventSink};
use agent_demo_lib::config::Config;
use agent_demo_lib::events::AgentEvent;
use agent_demo_lib::tasks::TaskRegistry;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv::dotenv().ok();

    let config = Config::from_env()?;
    let registry = TaskRegistry::default();

    let prompt = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "What is 2+3? Use the sum tool.".to_string());

    println!("model: {}", config.default_model);
    println!("endpoint: {}\n", config.anthropic_base_url);

    let sink: EventSink = Arc::new(|event| match event {
        AgentEvent::RunStarted { turn_id } => eprintln!("[run {turn_id}]"),
        AgentEvent::CompactionStarted { attempt } => {
            eprintln!("[compacting the agent's view: {attempt:?}]")
        }
        AgentEvent::CompactionFinished => eprintln!("[the agent's view is shortened]"),
        AgentEvent::BlockStarted { kind } => eprintln!("[{kind} start]"),
        AgentEvent::ReasoningDelta { text } => eprint!("[thinking] {text}"),
        AgentEvent::TextDelta { text } => print!("{text}"),
        AgentEvent::BlockEnded { kind } => eprintln!("[{kind} end]"),
        AgentEvent::ToolCall {
            tool_call_id,
            tool_name,
            input,
        } => eprintln!("\n[tool call {tool_call_id}] {tool_name} {input}"),
        AgentEvent::ToolResult {
            tool_call_id,
            output,
            is_error,
            ..
        } => eprintln!("[tool result {tool_call_id}] {output} (is_error={is_error})"),
        AgentEvent::RunFinished { status } => eprintln!("\n[finished: {status}]"),
        AgentEvent::Error { message } => eprintln!("[error] {message}"),
    });

    let outcome = run_agent(
        &config,
        &registry,
        "smoke-turn",
        "You are a helpful assistant.",
        &config.default_model,
        prompt,
        Vec::new(),
        sink,
        tokio_util::sync::CancellationToken::new(),
    )
    .await;

    println!("\n\n=== parts ({}) ===", outcome.parts.len());
    for part in &outcome.parts {
        let body = part
            .text
            .clone()
            .or_else(|| part.data.as_ref().map(|data| data.to_string()))
            .unwrap_or_default();
        println!("  {:<12} {}", part.kind, body);
    }
    println!("status: {}", outcome.status);

    // The caller decides what to do about a failure, so the error is
    // reported here rather than streamed.
    if let Some(error) = &outcome.error {
        eprintln!("[error] {error}");
    }

    Ok(())
}
