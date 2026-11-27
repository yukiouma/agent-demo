use rig::core::completion::message::Message;
use tauri::{ipc::Channel, State};

use crate::agent::{run_agent, to_rig_messages, EventSink, RunOutcome};
use crate::compact;
use crate::dto::{
    ConversationDetail, ConversationDto, InsertTurnRequest, ModelDto, PartPayload, SummaryDto,
    TurnDto, UserDto,
};
use crate::events::{AgentEvent, CompactionAttempt};
use crate::state::AppState;

#[tauri::command]
pub async fn login(
    state: State<'_, AppState>,
    username: String,
    password: String,
) -> Result<UserDto, String> {
    state
        .server
        .login(&username, &password)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn logout(state: State<'_, AppState>) {
    state.server.clear_credentials();
}

#[tauri::command]
pub async fn list_models(state: State<'_, AppState>) -> Result<Vec<ModelDto>, String> {
    state
        .server
        .list_models()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn list_conversations(state: State<'_, AppState>) -> Result<Vec<ConversationDto>, String> {
    state
        .server
        .list_conversations()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn create_conversation(
    state: State<'_, AppState>,
    title: Option<String>,
    system_prompt: Option<String>,
    model_id: Option<String>,
) -> Result<ConversationDto, String> {
    state
        .server
        .create_conversation(title, system_prompt, model_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn get_conversation(
    state: State<'_, AppState>,
    id: String,
) -> Result<ConversationDetail, String> {
    state
        .server
        .get_conversation(&id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn update_conversation(
    state: State<'_, AppState>,
    id: String,
    title: Option<String>,
    system_prompt: Option<String>,
    model_id: Option<String>,
) -> Result<ConversationDto, String> {
    state
        .server
        .update_conversation(&id, title, system_prompt, model_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn switch_branch(
    state: State<'_, AppState>,
    conversation_id: String,
    leaf_turn_id: String,
) -> Result<ConversationDto, String> {
    state
        .server
        .post_branch(&conversation_id, &leaf_turn_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn send_message(
    state: State<'_, AppState>,
    conversation_id: String,
    content: String,
    user_message_id: String,
    on_event: Channel<AgentEvent>,
) -> Result<(), String> {
    run_turn(
        state.inner(),
        conversation_id,
        None,
        content,
        user_message_id,
        channel_sink(on_event),
    )
    .await
}

#[tauri::command]
pub async fn fork_message(
    state: State<'_, AppState>,
    conversation_id: String,
    fork_from_turn_id: String,
    content: String,
    user_message_id: String,
    on_event: Channel<AgentEvent>,
) -> Result<(), String> {
    run_turn(
        state.inner(),
        conversation_id,
        Some(fork_from_turn_id),
        content,
        user_message_id,
        channel_sink(on_event),
    )
    .await
}

#[tauri::command]
pub fn cancel_run(state: State<'_, AppState>, conversation_id: String) {
    state.cancel_run(&conversation_id);
}

/// Deletes a conversation and everything in it.
///
/// A run in flight is stopped first. Its reply is written to the conversation
/// when it finishes, and a conversation that no longer exists cannot hold it.
#[tauri::command]
pub async fn delete_conversation(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.cancel_run(&id);

    state
        .server
        .delete_conversation(&id)
        .await
        .map_err(|error| error.to_string())
}

/// Turns a Tauri channel into an event sink.
fn channel_sink(on_event: Channel<AgentEvent>) -> EventSink {
    std::sync::Arc::new(move |event| {
        let _ = on_event.send(event);
    })
}

/// The shared shape of sending a message and forking a branch: record the
/// user's turn, run the agent on it, then record the agent's turn.
///
/// `fork_from_turn_id` is the turn a fork takes the place of, when the
/// message starts a new branch rather than continuing the active one.
pub async fn run_turn(
    state: &AppState,
    conversation_id: String,
    fork_from_turn_id: Option<String>,
    content: String,
    user_message_id: String,
    sink: EventSink,
) -> Result<(), String> {
    let user_turn = match &fork_from_turn_id {
        Some(fork_from) => state
            .server
            .post_fork(&conversation_id, fork_from, &content, &user_message_id)
            .await
            .map_err(|error| error.to_string())?,
        None => state
            .server
            .post_message(&conversation_id, &content, &user_message_id)
            .await
            .map_err(|error| error.to_string())?,
    };

    // The branch the new turn belongs to, minus the turn we just made: that
    // is the agent's history.
    let detail = state
        .server
        .get_conversation(&conversation_id)
        .await
        .map_err(|error| error.to_string())?;

    // The system prompt is the conversation's system turn. It is the
    // preamble the model is given, not a message in its history.
    let system_prompt = detail
        .path
        .iter()
        .find(|turn| turn.role == "system")
        .map(|turn| {
            turn.parts
                .iter()
                .filter(|part| part.kind == "text")
                .filter_map(|part| part.text.clone())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .ok_or_else(|| "the conversation has no system turn".to_string())?;

    let history_turns: Vec<TurnDto> = detail
        .path
        .iter()
        .filter(|turn| turn.role != "system" && turn.id != user_turn.id)
        .cloned()
        .collect();

    let agent_turn_id = uuid::Uuid::new_v4().to_string();
    let cancel = state.start_run(&conversation_id);

    // The window the model gives us, and the room the branch's turns have
    // inside it once the prompt, the preamble and the answer are paid for.
    let window = context_window(state, &user_turn.model_id).await?;
    let overhead = state.overhead(&conversation_id);
    let room = compact::room(window, &system_prompt, &content, overhead);
    let summary_room = compact::summary_room(window, overhead);

    // The summaries of this branch, shallowest cut first. A new one joins
    // them as it is written.
    let mut summaries = detail.summaries.clone();

    let plan = compact::plan(&history_turns, &summaries, room, summary_room);

    if !plan.fits {
        // The branch is too long to summarise in one piece: the material the
        // summariser would be given does not fit its own room, and sealing
        // more of it does not help.
        return fail_run(
            state,
            &conversation_id,
            &agent_turn_id,
            &user_turn,
            "the conversation is too long to summarise in one piece",
            &sink,
        )
        .await;
    }

    let mut summary = plan.summary.clone();
    let mut raw = plan.raw.clone();

    if let Some(seal) = &plan.seal {
        match write_summary(
            state,
            &conversation_id,
            &user_turn.model_id,
            seal,
            CompactionAttempt::Planned,
            &sink,
        )
        .await
        {
            Ok(written) => {
                summaries.push(written.clone());
                summary = Some(written);
            }
            Err(error) => {
                // The run fails with the summary's error, recorded as an
                // agent turn like any other failed run: the transcript shows
                // exactly what went wrong.
                return fail_run(
                    state,
                    &conversation_id,
                    &agent_turn_id,
                    &user_turn,
                    &error,
                    &sink,
                )
                .await;
            }
        }
    }

    let mut history = agent_history(summary.as_ref(), &raw);

    let mut outcome = run_agent(
        &state.config,
        &state.tasks,
        &agent_turn_id,
        &system_prompt,
        &user_turn.model_id,
        content.clone(),
        history.clone(),
        sink.clone(),
        cancel.clone(),
    )
    .await;

    // The reactive net: the provider refused the request because the branch
    // did not fit. Aim at half the room and try once more.
    if should_retry(&outcome) {
        let retry = compact::plan(&history_turns, &summaries, room / 2, summary_room);

        if let Some(seal) = &retry.seal {
            match write_summary(
                state,
                &conversation_id,
                &user_turn.model_id,
                seal,
                CompactionAttempt::Retry,
                &sink,
            )
            .await
            {
                Ok(written) => {
                    summaries.push(written.clone());
                    summary = Some(written);
                    raw = retry.raw.clone();

                    history = agent_history(summary.as_ref(), &raw);

                    outcome = run_agent(
                        &state.config,
                        &state.tasks,
                        &agent_turn_id,
                        &system_prompt,
                        &user_turn.model_id,
                        content.clone(),
                        history.clone(),
                        sink.clone(),
                        cancel.clone(),
                    )
                    .await;
                }
                Err(error) => {
                    // The summary could not be written for the retry either,
                    // so the run fails with its error, as it would have if
                    // this were the first attempt.
                    return fail_run(
                        state,
                        &conversation_id,
                        &agent_turn_id,
                        &user_turn,
                        &error,
                        &sink,
                    )
                    .await;
                }
            }
        }
    }

    state.finish_run(&conversation_id);

    // The failure the user needs to see.
    if let Some(error) = &outcome.error {
        sink(AgentEvent::Error {
            message: error.clone(),
        });
    }

    // What the request carried beyond its text: the tool schemas and the
    // tokeniser's slack, measured against what we sent it.
    if let Some(measured) = outcome.input_tokens {
        let sent = compact::estimate_tokens(&system_prompt)
            + compact::estimate_messages(&history)
            + compact::estimate_tokens(&content);

        state.set_overhead(&conversation_id, measured.saturating_sub(sent));
    }

    // The agent's turn is written even when the run failed or was cancelled:
    // whatever it produced is kept, with an error part saying what happened.
    state
        .server
        .post_turn(
            &conversation_id,
            &InsertTurnRequest {
                turn_id: agent_turn_id,
                parent_turn_id: Some(user_turn.id),
                role: "agent".to_string(),
                model_id: user_turn.model_id,
                parts: outcome.parts,
            },
        )
        .await
        .map_err(|error| error.to_string())?;

    Ok(())
}

/// The model's context window.
///
/// The catalogue carries it. A model the catalogue does not know gets a
/// conservative one, because a missing setting should fail towards
/// protecting the run rather than towards letting it fail at the worst
/// moment.
async fn context_window(state: &AppState, model_id: &str) -> Result<u64, String> {
    let models = state
        .server
        .list_models()
        .await
        .map_err(|error| error.to_string())?;

    Ok(models
        .iter()
        .find(|model| model.id == model_id)
        .and_then(|model| model.context_window)
        .map(|window| window as u64)
        .unwrap_or(compact::DEFAULT_CONTEXT_WINDOW))
}

/// The messages the agent is given.
///
/// The summary is a system message so that it rides with the preamble in the
/// provider's `system` array: it is context about the conversation, not
/// something the user said.
fn agent_history(summary: Option<&SummaryDto>, raw: &[TurnDto]) -> Vec<Message> {
    let mut messages = to_rig_messages(raw);

    if let Some(summary) = summary {
        messages.insert(0, Message::system(summary.text.clone()));
    }

    messages
}

/// Asks the model for a summary of the turns it cannot be sent, and records
/// it.
///
/// The user is told while it happens: the summary takes a few seconds to
/// write, and the silence would otherwise read as a hang.
async fn write_summary(
    state: &AppState,
    conversation_id: &str,
    model_id: &str,
    seal: &compact::Seal,
    attempt: CompactionAttempt,
    sink: &EventSink,
) -> Result<SummaryDto, String> {
    sink(AgentEvent::CompactionStarted { attempt });

    let text = compact::summarise(&state.config, model_id, seal)
        .await
        .map_err(|error| format!("could not summarise the conversation: {error}"))?;

    let summary = state
        .server
        .post_summary(conversation_id, &seal.upto_turn_id, &text)
        .await
        .map_err(|error| error.to_string())?;

    sink(AgentEvent::CompactionFinished);

    Ok(summary)
}

/// Fails the run with an error, recording it as an agent turn.
///
/// A run that fails is recorded like any other: the transcript says what
/// happened, rather than leaving the user's message standing unanswered.
async fn fail_run(
    state: &AppState,
    conversation_id: &str,
    agent_turn_id: &str,
    user_turn: &TurnDto,
    error: &str,
    sink: &EventSink,
) -> Result<(), String> {
    sink(AgentEvent::Error {
        message: error.to_string(),
    });

    state.finish_run(conversation_id);

    state
        .server
        .post_turn(
            conversation_id,
            &InsertTurnRequest {
                turn_id: agent_turn_id.to_string(),
                parent_turn_id: Some(user_turn.id.clone()),
                role: "agent".to_string(),
                model_id: user_turn.model_id.clone(),
                parts: vec![PartPayload::text("error", error)],
            },
        )
        .await
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Whether a failed run is worth another try.
///
/// A request the provider refused because it did not fit the window is worth
/// retrying with a shorter branch. One that failed after a tool ran is not:
/// the tool would run again, and the task it started would run twice.
fn should_retry(outcome: &RunOutcome) -> bool {
    outcome.status == "failed"
        && !outcome
            .parts
            .iter()
            .any(|part| part.kind == "tool_call")
        && outcome.error.as_deref().is_some_and(is_context_error)
}

/// Whether a failure is the provider refusing the request because it did not
/// fit the model's window.
fn is_context_error(error: &str) -> bool {
    let error = error.to_lowercase();

    error.contains("context length")
        || error.contains("context_length")
        || error.contains("maximum context")
        || error.contains("too many tokens")
        || error.contains("reduce the length")
}
