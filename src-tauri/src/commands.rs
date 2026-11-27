use tauri::{ipc::Channel, State};

use crate::agent::{run_agent, to_rig_messages, EventSink};
use crate::dto::{
    ConversationDetail, ConversationDto, InsertTurnRequest, ModelDto, TurnDto, UserDto,
};
use crate::events::AgentEvent;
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

    let history = to_rig_messages(&history_turns);

    let agent_turn_id = uuid::Uuid::new_v4().to_string();
    let cancel = state.start_run(&conversation_id);

    let outcome = run_agent(
        &state.config,
        &state.tasks,
        &agent_turn_id,
        &system_prompt,
        &user_turn.model_id,
        content,
        history,
        sink,
        cancel,
    )
    .await;

    state.finish_run(&conversation_id);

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
