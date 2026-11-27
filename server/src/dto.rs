use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The wire contract between the axum server and the desktop app.
///
/// These live in the server crate's library so that both sides compile
/// against the same types rather than against copies of them.

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserDto {
    pub id: String,
    pub username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelDto {
    /// The model id sent to the LLM endpoint, e.g. `gpt-oss:20b`.
    pub id: String,
    pub display_name: String,
    /// How many tokens the model can hold at once — its prompt plus its
    /// answer. `None` when the catalogue does not know, and the app then
    /// assumes a conservative window.
    pub context_window: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationDto {
    pub id: String,
    pub title: String,
    pub model_id: String,
    /// The turn a new message continues from — the active branch.
    pub current_leaf_turn_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// A short excerpt of the active branch's most recent text.
    pub preview: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartDto {
    pub id: String,
    pub turn_id: String,
    pub ordinal: i32,
    /// `text` | `reasoning` | `tool_call` | `tool_result` | `error`
    pub kind: String,
    pub text: Option<String>,
    pub data: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnDto {
    pub id: String,
    pub conversation_id: String,
    pub parent_turn_id: Option<String>,
    /// `user` | `agent` | `system`
    pub role: String,
    pub model_id: String,
    pub created_at: DateTime<Utc>,
    pub parts: Vec<PartDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationDetail {
    pub conversation: ConversationDto,
    /// Every turn in the conversation, including turns on other branches.
    pub turns: Vec<TurnDto>,
    /// The active branch's turns, oldest first.
    pub path: Vec<TurnDto>,
    /// The summaries that cover a prefix of the active branch, shallowest
    /// cut first. A summary is only useful if the branch passes through the
    /// turn it covers, so a summary of another branch is not here.
    pub summaries: Vec<SummaryDto>,
}

/// The agent's account of the turns below a point on a branch.
///
/// It is what the agent is given in place of those turns when the branch no
/// longer fits the model's context window. The turns themselves are unchanged.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SummaryDto {
    pub id: String,
    pub conversation_id: String,
    /// The last turn the summary covers.
    pub upto_turn_id: String,
    pub text: String,
    pub created_at: DateTime<Utc>,
}

// --- requests ---------------------------------------------------------------

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct CreateConversationRequest {
    pub title: Option<String>,
    pub system_prompt: Option<String>,
    pub model_id: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateConversationRequest {
    pub title: Option<String>,
    pub system_prompt: Option<String>,
    pub model_id: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateTurnRequest {
    pub content: String,
    /// The id the client already uses for the message it rendered, so the
    /// persisted turn and the rendered message are the same row.
    pub turn_id: Option<String>,
}

#[derive(Deserialize)]
pub struct ForkRequest {
    /// The user turn the new branch takes the place of.
    ///
    /// The new turn becomes the forked turn's sibling: it shares everything
    /// above it, and the forked turn and its reply leave the branch.
    pub fork_from_turn_id: String,
    pub content: String,
    pub turn_id: Option<String>,
}

#[derive(Deserialize)]
pub struct SwitchBranchRequest {
    pub leaf_turn_id: String,
}

/// A summary of the turns below a point on a branch.
///
/// The desktop app writes it: it is the one that talks to the model, and so
/// the one that can ask for a summary.
#[derive(Deserialize)]
pub struct InsertSummaryRequest {
    /// The last turn the summary covers.
    pub upto_turn_id: String,
    pub text: String,
}

/// A turn and its parts, written in one transaction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InsertTurnRequest {
    pub turn_id: String,
    pub parent_turn_id: Option<String>,
    pub role: String,
    pub model_id: String,
    pub parts: Vec<PartPayload>,
}

/// One part of a turn.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartPayload {
    pub kind: String,
    pub text: Option<String>,
    pub data: Option<serde_json::Value>,
}

impl PartPayload {
    pub fn text(kind: &str, text: impl Into<String>) -> Self {
        Self {
            kind: kind.to_string(),
            text: Some(text.into()),
            data: None,
        }
    }

    pub fn data(kind: &str, data: serde_json::Value) -> Self {
        Self {
            kind: kind.to_string(),
            text: None,
            data: Some(data),
        }
    }
}
