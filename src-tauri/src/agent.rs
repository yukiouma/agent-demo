use futures::StreamExt;
use rig::core::completion::message::{
    AssistantContent, CallId, Message, Text, ToolCall, ToolFunction, ToolName, ToolResult,
    ToolResultContent,
};
use rig::core::providers::anthropic::{AnthropicConfig, Messages};
use rig::core::streaming::{Item, PartKind, StreamEvent};
use rig::prelude::{AgentBuilder, MultiTurnStreamItem};
use tokio_util::sync::CancellationToken;

use crate::compact::MAX_TOKENS;
use crate::config::Config;
use crate::dto::{PartDto, PartPayload, TurnDto};
use crate::events::AgentEvent;
use crate::tasks::TaskRegistry;
use crate::tools::{
    check_task_tool, spawn_subagent_tool, start_task_tool, CurrentTimestamp, Subtract, Sum,
};

/// Builds the model for an Ollama (or any Anthropic-compatible) endpoint.
pub fn build_model(config: &Config, model_id: &str) -> rig::Model<Messages> {
    let client = AnthropicConfig::new(config.anthropic_api_key.as_str())
        .with_base_url(config.anthropic_base_url.as_str())
        .client();

    let mut model = client.completion(model_id);

    // Anthropic's wire requires `max_tokens`, and rig derives it from its
    // catalogue of Claude model ids. An Ollama model id is not in that
    // catalogue, so without an explicit default every request is rejected
    // locally before it reaches the network.
    model.wire = model.wire.clone().with_default_max_tokens(4096);

    model
}

/// Where the run's events go. The desktop app passes a Tauri channel; a test
/// passes a closure that prints them.
pub type EventSink = std::sync::Arc<dyn Fn(AgentEvent) + Send + Sync>;

pub struct RunOutcome {
    pub parts: Vec<PartPayload>,
    pub status: String,
    /// What went wrong, when the run failed.
    ///
    /// The caller decides what to do about it: a failure because the
    /// conversation no longer fits the model's window is worth another try,
    /// and one that is not is worth showing the user.
    pub error: Option<String>,
    /// How many tokens the run's first request took, when the provider
    /// reported it.
    ///
    /// This is the size of the branch as the model saw it, which is what the
    /// next run's size is projected from.
    pub input_tokens: Option<u64>,
}

/// Runs the agent for one turn, streaming events to the frontend and
/// collecting the turn's parts.
pub async fn run_agent(
    config: &Config,
    registry: &TaskRegistry,
    turn_id: &str,
    system_prompt: &str,
    model_id: &str,
    prompt: String,
    history: Vec<Message>,
    sink: EventSink,
    cancel: CancellationToken,
) -> RunOutcome {
    let mut parts: Vec<PartPayload> = Vec::new();
    let mut failure: Option<String> = None;
    let mut input_tokens: Option<u64> = None;

    sink(AgentEvent::RunStarted {
        turn_id: turn_id.to_string(),
    });

    let model = build_model(config, model_id);

    let agent = AgentBuilder::new(model)
        .name("agent-demo")
        .preamble(system_prompt.to_string())
        .max_tokens(MAX_TOKENS)
        .tool(CurrentTimestamp)
        .tool(Sum)
        .tool(Subtract)
        .dynamic_tool(start_task_tool(registry.clone()))
        .dynamic_tool(check_task_tool(registry.clone()))
        .dynamic_tool(spawn_subagent_tool(
            config.clone(),
            model_id.to_string(),
            system_prompt.to_string(),
            registry.clone(),
        ))
        .build();

    let mut stream = agent
        .prompt(prompt)
        .history(history)
        .max_turns(16)
        .stream();

    let mut status = "completed".to_string();

    loop {
        let next = tokio::select! {
            _ = cancel.cancelled() => {
                status = "cancelled".to_string();
                break;
            }
            item = stream.next() => item,
        };

        let Some(item) = next else {
            break;
        };

        match item {
            Ok(MultiTurnStreamItem::StreamAssistantItem(Item::Event(event))) => {
                match event {
                    StreamEvent::Start { kind, .. } => match kind {
                        PartKind::Text => {
                            sink(AgentEvent::block_started("text"));
                        }
                        PartKind::Reasoning => {
                            sink(AgentEvent::block_started("reasoning"));
                        }
                        _ => {}
                    },
                    StreamEvent::Text { text, .. } => {
                        sink(AgentEvent::TextDelta { text });
                    }
                    StreamEvent::Reasoning { text, .. } => {
                        sink(AgentEvent::ReasoningDelta { text });
                    }
                    StreamEvent::End { content, .. } => match content {
                        AssistantContent::Text(text) => {
                            parts.push(PartPayload::text("text", text.text));
                            sink(AgentEvent::block_ended("text"));
                        }
                        AssistantContent::Reasoning(reasoning) => {
                            if !reasoning.redacted && !reasoning.text.is_empty() {
                                parts.push(PartPayload::text("reasoning", reasoning.text));
                            }
                            sink(AgentEvent::block_ended("reasoning"));
                        }
                        AssistantContent::ToolCall(call) => {
                            let tool_call_id = call.id.to_string();
                            let tool_name = call.function.name.as_str().to_string();
                            let input =
                                serde_json::Value::Object(call.function.arguments.clone());

                            parts.push(PartPayload::data(
                                "tool_call",
                                serde_json::json!({
                                    "tool_call_id": tool_call_id,
                                    "tool_name": tool_name,
                                    "input": input,
                                }),
                            ));

                            sink(AgentEvent::ToolCall {
                                tool_call_id,
                                tool_name,
                                input,
                            });
                        }
                        _ => {}
                    },
                    StreamEvent::Arguments { .. } => {}
                }
            }
            Ok(MultiTurnStreamItem::ToolResult { tool_result }) => {
                let tool_call_id = tool_result.call.to_string();
                let tool_name = tool_result.name.as_str().to_string();
                let output = tool_result_content_to_json(&tool_result.content);

                parts.push(PartPayload::data(
                    "tool_result",
                    serde_json::json!({
                        "tool_call_id": tool_call_id,
                        "tool_name": tool_name,
                        "output": output,
                        "is_error": tool_result.is_error,
                    }),
                ));

                sink(AgentEvent::ToolResult {
                    tool_call_id,
                    tool_name,
                    output,
                    is_error: tool_result.is_error,
                });
            }
            Ok(MultiTurnStreamItem::FinalResponse(response)) => {
                // The first completion call is the request the branch was
                // sent in, before the tool loop grew it. Its input is the
                // size the next run's size is projected from.
                input_tokens = response
                    .completion_calls
                    .first()
                    .and_then(|call| call.usage.input_tokens);
            }
            Ok(_) => {}
            Err(error) => {
                status = "failed".to_string();
                failure = Some(error.to_string());
                parts.push(PartPayload::text("error", error.to_string()));
                break;
            }
        }
    }

    if status == "cancelled" {
        parts.push(PartPayload::text(
            "error",
            "you stopped this before the agent finished",
        ));
    }

    RunOutcome {
        parts,
        status,
        error: failure,
        input_tokens,
    }
}

/// Runs a nested agent to completion and collects its answer.
///
/// The sub-agent gets the same tools as its parent except `spawn_subagent`,
/// which is how "sub-agents cannot create sub-agents" is enforced.
pub async fn run_subagent(
    config: &Config,
    model_id: &str,
    system_prompt: &str,
    registry: &TaskRegistry,
    task: &str,
) -> anyhow::Result<serde_json::Value> {
    let model = build_model(config, model_id);

    let agent = AgentBuilder::new(model)
        .name("agent-demo-subagent")
        .preamble(system_prompt.to_string())
        .max_tokens(2048)
        .tool(CurrentTimestamp)
        .tool(Sum)
        .tool(Subtract)
        .dynamic_tool(start_task_tool(registry.clone()))
        .dynamic_tool(check_task_tool(registry.clone()))
        .build();

    let mut stream = agent.prompt(task.to_string()).max_turns(8).stream();

    let mut answer = String::new();
    let mut tools_used: Vec<String> = Vec::new();

    while let Some(item) = stream.next().await {
        match item? {
            MultiTurnStreamItem::ToolCall { tool_call } => {
                tools_used.push(tool_call.function.name.as_str().to_string());
            }
            MultiTurnStreamItem::FinalResponse(response) => {
                answer = response.output();
            }
            _ => {}
        }
    }

    Ok(serde_json::json!({
        "answer": answer,
        "tools_used": tools_used,
    }))
}

/// Rebuilds the model's message history from the turns on a branch.
///
/// An agent turn may hold several tool calls and results in one row, so a
/// single turn can expand into several rig messages: an assistant message
/// carrying the text and the call, a user message carrying the result, and
/// another assistant message for what came after.
///
/// The system turn is the preamble, not a message, so it is not replayed.
pub fn to_rig_messages(turns: &[TurnDto]) -> Vec<Message> {
    let mut messages: Vec<Message> = Vec::new();

    for turn in turns {
        if turn.role == "system" {
            continue;
        }

        if turn.role == "user" {
            let text = turn
                .parts
                .iter()
                .filter(|part| part.kind == "text")
                .filter_map(|part| part.text.clone())
                .collect::<Vec<_>>()
                .join("\n");

            if !text.trim().is_empty() {
                messages.push(Message::user(text));
            }
            continue;
        }

        let mut assistant: Vec<AssistantContent> = Vec::new();

        for part in &turn.parts {
            match part.kind.as_str() {
                "text" => {
                    if let Some(text) = &part.text {
                        if !text.is_empty() {
                            assistant.push(AssistantContent::Text(Text::new(text.clone())));
                        }
                    }
                }
                "tool_call" => {
                    if let Some(call) = tool_call_from_part(part) {
                        assistant.push(AssistantContent::ToolCall(call));
                    }
                }
                "tool_result" => {
                    if !assistant.is_empty() {
                        messages.push(Message::from(std::mem::take(&mut assistant)));
                    }
                    if let Some(result) = tool_result_from_part(part) {
                        messages.push(Message::from(rig::core::completion::message::UserContent::ToolResult(result)));
                    }
                }
                // Reasoning is shown in the UI but not replayed to the model.
                _ => {}
            }
        }

        if !assistant.is_empty() {
            messages.push(Message::from(assistant));
        }
    }

    messages
}

fn tool_call_from_part(part: &PartDto) -> Option<ToolCall> {
    let data = part.data.as_ref()?;
    let tool_call_id = data.get("tool_call_id")?.as_str()?;
    let tool_name = data.get("tool_name")?.as_str()?;
    let input = data
        .get("input")
        .cloned()
        .unwrap_or_else(|| serde_json::Value::Object(Default::default()));

    let name = ToolName::new(tool_name).ok()?;
    let function = ToolFunction::new(name, input);

    Some(ToolCall::new(CallId::from_wire(tool_call_id), function))
}

fn tool_result_from_part(part: &PartDto) -> Option<ToolResult> {
    let data = part.data.as_ref()?;
    let tool_call_id = data.get("tool_call_id")?.as_str()?;
    let tool_name = data.get("tool_name")?.as_str()?;

    let output = data.get("output").cloned().unwrap_or(serde_json::Value::Null);
    let is_error = data
        .get("is_error")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);

    let content = match output {
        serde_json::Value::String(text) => vec![ToolResultContent::text(text)],
        serde_json::Value::Null => vec![ToolResultContent::text("")],
        other => vec![ToolResultContent::json(other)],
    };

    Some(ToolResult {
        call: CallId::from_wire(tool_call_id),
        name: ToolName::new(tool_name).ok()?,
        content,
        is_error,
    })
}

fn tool_result_content_to_json(content: &[ToolResultContent]) -> serde_json::Value {
    let values: Vec<serde_json::Value> = content
        .iter()
        .map(|item| match item {
            ToolResultContent::Text(text) => serde_json::Value::String(text.text.clone()),
            ToolResultContent::Json { value } => value.clone(),
            _ => serde_json::Value::Null,
        })
        .collect();

    match values.len() {
        0 => serde_json::Value::Null,
        1 => values.into_iter().next().unwrap_or(serde_json::Value::Null),
        _ => serde_json::Value::Array(values),
    }
}
