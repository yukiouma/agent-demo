//! Compaction: shortening the agent's view of a branch.
//!
//! A conversation is a tree, and the agent is shown one branch of it. When
//! that branch no longer fits the model's context window, the agent is given
//! a summary of its older turns in place of the turns themselves.
//!
//! The tree is not touched. A summary is the agent's view of the branch, not
//! the branch: the transcript still shows everything that was said, and the
//! turns a summary covers are still there to be forked from.

use rig::core::completion::message::{
    AssistantContent, Message, ToolResultContent, UserContent,
};
use rig::core::completion::CompletionRequest;

use crate::agent::{build_model, to_rig_messages};
use crate::config::Config;
use crate::dto::{SummaryDto, TurnDto};

/// The window assumed for a model whose row carries none.
///
/// A missing setting should fail towards protecting the run rather than
/// towards letting it fail at the worst moment.
pub const DEFAULT_CONTEXT_WINDOW: u64 = 32_768;

/// What the agent may answer with.
///
/// The answer comes out of the same window as the prompt, so it is paid for
/// before the branch's turns are.
pub const MAX_TOKENS: u64 = 4096;

/// How long a summary is asked to be, in words.
///
/// A summary is folded forward as the branch grows, so it has to stay small:
/// one that compounds is one that is eventually wrong.
pub const SUMMARY_WORDS: usize = 400;

/// What a summary is assumed to cost, in tokens.
///
/// The summary is written to a target rather than to an exact size, so the
/// room it takes is assumed. The provider's own refusal is the net under
/// this assumption.
pub const SUMMARY_TOKENS: u64 = 600;

/// What the summary call may answer with.
pub const SUMMARY_MAX_TOKENS: u64 = 1024;

/// The instructions the summary is written under.
const SUMMARY_PREAMBLE: &str = "\
You are summarising a conversation so that it can continue after the earlier \
turns are dropped. You are accurate and concrete: you keep the facts that \
were established and the decisions that were made, and you invent nothing.";

/// Roughly how many tokens a piece of text is worth.
///
/// There is no tokeniser here — rig has none — so this is the usual rule of
/// thumb: about four characters to a token.
pub fn estimate_tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(4)
}

/// Roughly how many tokens a set of messages is worth.
pub fn estimate_messages(messages: &[Message]) -> u64 {
    messages.iter().map(estimate_message).sum()
}

fn estimate_message(message: &Message) -> u64 {
    match message {
        Message::System { content } => estimate_tokens(content),
        Message::User { content } => content.iter().map(estimate_user_content).sum(),
        Message::Assistant(message) => message
            .content
            .iter()
            .map(estimate_assistant_content)
            .sum(),
    }
}

fn estimate_user_content(content: &UserContent) -> u64 {
    match content {
        UserContent::Text(text) => estimate_tokens(&text.text),
        UserContent::ToolResult(result) => result
            .content
            .iter()
            .map(estimate_tool_result_content)
            .sum(),
        _ => 0,
    }
}

fn estimate_assistant_content(content: &AssistantContent) -> u64 {
    match content {
        AssistantContent::Text(text) => estimate_tokens(&text.text),
        AssistantContent::ToolCall(call) => {
            estimate_tokens(call.function.name.as_str())
                + estimate_tokens(&serde_json::Value::Object(call.function.arguments.clone()).to_string())
        }
        _ => 0,
    }
}

fn estimate_tool_result_content(content: &ToolResultContent) -> u64 {
    match content {
        ToolResultContent::Text(text) => estimate_tokens(&text.text),
        ToolResultContent::Json { value } => estimate_tokens(&value.to_string()),
        _ => 0,
    }
}

/// How many tokens the summary and the branch's turns may take between them.
///
/// The prompt, the preamble and the answer are paid for first.
pub fn room(window: u64, preamble: &str, prompt: &str, overhead: u64) -> u64 {
    let fixed = estimate_tokens(preamble) + estimate_tokens(prompt) + overhead + MAX_TOKENS;

    window.saturating_sub(fixed)
}

/// How many tokens the material handed to the summariser may take.
///
/// The summary is written by a call of its own, which has its own room: the
/// material has to fit in it, or there is no summary to be had.
pub fn summary_room(window: u64, overhead: u64) -> u64 {
    window.saturating_sub(overhead + SUMMARY_MAX_TOKENS)
}

/// What the agent is given for one run.
pub struct Plan {
    /// The summary in force. `None` when the branch is sent whole.
    pub summary: Option<SummaryDto>,
    /// The turns sent as they were said.
    pub raw: Vec<TurnDto>,
    /// The summary that has to be written before the run, if any.
    pub seal: Option<Seal>,
    /// Whether the view fits the window.
    ///
    /// It does not when the branch is too long to summarise in one piece:
    /// the material the summariser would be given does not fit its own room,
    /// and no amount of sealing makes it fit.
    pub fits: bool,
}

/// The turns a new summary would cover.
pub struct Seal {
    /// The summary already in force, which the new one continues.
    pub previous: Option<SummaryDto>,
    /// The turns to add to it.
    pub turns: Vec<TurnDto>,
    /// The turn the new summary covers through.
    pub upto_turn_id: String,
}

/// Chooses what the agent is given for a run.
///
/// `summaries` are the summaries of the branch, shallowest cut first. The
/// least compaction that fits is the one used: a summary is a loss, and there
/// is no reason to take one before it is needed.
///
/// `room` is how many tokens the summary and the branch's turns may take
/// between them, and `summary_room` how many the material handed to the
/// summariser may take.
pub fn plan(
    turns: &[TurnDto],
    summaries: &[SummaryDto],
    room: u64,
    summary_room: u64,
) -> Plan {
    // The whole branch, sent as it was said.
    if estimate_messages(&to_rig_messages(turns)) <= room {
        return Plan {
            summary: None,
            raw: turns.to_vec(),
            seal: None,
            fits: true,
        };
    }

    // The least compaction that fits.
    for summary in summaries {
        let raw = turns_after(turns, &summary.upto_turn_id);
        let size = estimate_tokens(&summary.text) + estimate_messages(&to_rig_messages(&raw));

        if size <= room {
            return Plan {
                summary: Some(summary.clone()),
                raw,
                seal: None,
                fits: true,
            };
        }
    }

    // Nothing fits: the older turns have to be summarised.
    //
    // The floor is the deepest summary already in force. A turn that has
    // been summarised stays summarised — unsealing it would mean sending
    // turns the window cannot hold.
    let floor = summaries
        .last()
        .and_then(|summary| {
            turns
                .iter()
                .position(|turn| turn.id == summary.upto_turn_id)
        })
        .map(|index| index + 1)
        .unwrap_or(0);

    // Seal the oldest turns first, until what is left fits alongside the
    // summary that will stand in for them.
    let mut cut = floor;
    let mut raw_size = estimate_messages(&to_rig_messages(&turns[floor..]));
    let mut material = summaries
        .last()
        .map(|summary| estimate_tokens(&summary.text))
        .unwrap_or(0);

    while SUMMARY_TOKENS + raw_size > room && cut < turns.len() {
        let size = estimate_messages(&to_rig_messages(&turns[cut..cut + 1]));

        // The material is what the summariser is given: it has to fit the
        // summariser's own room, or there is no summary to be had.
        if material + size > summary_room {
            break;
        }

        raw_size -= size;
        material += size;
        cut += 1;
    }

    let fits = SUMMARY_TOKENS + raw_size <= room;

    let seal = (cut > floor).then(|| Seal {
        previous: summaries.last().cloned(),
        turns: turns[floor..cut].to_vec(),
        upto_turn_id: turns[cut - 1].id.clone(),
    });

    Plan {
        summary: None,
        raw: turns[cut..].to_vec(),
        seal,
        fits,
    }
}

/// The turns below a given turn, on the branch.
fn turns_after(turns: &[TurnDto], upto_turn_id: &str) -> Vec<TurnDto> {
    match turns.iter().position(|turn| turn.id == upto_turn_id) {
        Some(index) => turns[index + 1..].to_vec(),
        None => turns.to_vec(),
    }
}

/// Asks the model for a summary of the turns it cannot be sent.
pub async fn summarise(
    config: &Config,
    model_id: &str,
    seal: &Seal,
) -> anyhow::Result<String> {
    let model = build_model(config, model_id);

    let request = CompletionRequest::new(render_material(seal))
        .preamble(SUMMARY_PREAMBLE)
        .max_tokens(SUMMARY_MAX_TOKENS);

    let response = model.call(request).await?;

    Ok(response.text().trim().to_string())
}

/// The turns to be summarised, written out for the summariser to read.
fn render_material(seal: &Seal) -> String {
    let mut material = String::new();

    if let Some(previous) = &seal.previous {
        material.push_str("A summary of the earlier conversation so far:\n\n");
        material.push_str(&previous.text);
        material.push_str("\n\n");
    }

    material.push_str("The conversation continues:\n\n");
    material.push_str(&render_turns(&seal.turns));

    material.push_str("\n\nSummarise the conversation above.");
    material
}

/// The turns written out as a transcript, for a model to summarise.
fn render_turns(turns: &[TurnDto]) -> String {
    let mut out = String::new();

    for turn in turns {
        for part in &turn.parts {
            match part.kind.as_str() {
                "text" => {
                    let text = part.text.clone().unwrap_or_default();

                    if text.trim().is_empty() {
                        continue;
                    }

                    let who = if turn.role == "user" {
                        "User"
                    } else {
                        "Assistant"
                    };

                    out.push_str(&format!("{who}: {text}\n\n"));
                }

                "tool_call" => {
                    let Some(data) = part.data.as_ref() else {
                        continue;
                    };

                    let name = data.get("tool_name").and_then(|value| value.as_str());
                    let input = data.get("input").map(|value| value.to_string());

                    match (name, input) {
                        (Some(name), Some(input)) => out.push_str(&format!(
                            "Assistant called the tool `{name}` with {input}.\n\n"
                        )),
                        _ => {}
                    }
                }

                "tool_result" => {
                    let Some(data) = part.data.as_ref() else {
                        continue;
                    };

                    let output = data.get("output").map(|value| value.to_string());

                    if let Some(output) = output {
                        out.push_str(&format!("The tool returned: {output}\n\n"));
                    }
                }

                // Reasoning is shown in the transcript but never replayed to
                // the model, so it is not part of what the agent knows.
                _ => {}
            }
        }
    }

    out
}
