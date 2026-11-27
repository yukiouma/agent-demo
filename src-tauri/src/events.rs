use serde::Serialize;

/// The events the desktop app streams to the frontend over a Tauri channel.
///
/// This is the app's own protocol, not MUI's: the frontend maps these onto
/// MUI X Chat chunks. Keeping the boundary here means the backend never has to
/// know which UI library the frontend uses.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AgentEvent {
    /// The agent's reply turn exists; every later event belongs to it.
    RunStarted { turn_id: String },

    /// The branch is too long for the model's window, so the agent is being
    /// given a summary of its older turns before the run starts.
    ///
    /// This is a note for the user rather than part of the conversation: the
    /// summary itself is not a turn, and the turns it covers are unchanged.
    Compacting,

    /// A text or reasoning block opened.
    BlockStarted { kind: String },
    TextDelta { text: String },
    ReasoningDelta { text: String },
    /// A text or reasoning block closed.
    BlockEnded { kind: String },

    /// The model asked for a tool.
    ToolCall {
        tool_call_id: String,
        tool_name: String,
        input: serde_json::Value,
    },
    /// A tool finished.
    ToolResult {
        tool_call_id: String,
        tool_name: String,
        output: serde_json::Value,
        is_error: bool,
    },

    RunFinished { status: String },
    Error { message: String },
}

impl AgentEvent {
    pub fn block_started(kind: &str) -> Self {
        AgentEvent::BlockStarted {
            kind: kind.to_string(),
        }
    }

    pub fn block_ended(kind: &str) -> Self {
        AgentEvent::BlockEnded {
            kind: kind.to_string(),
        }
    }
}
