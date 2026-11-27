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

    /// The agent's view of the branch is being shortened: the agent is being
    /// given a summary of the branch's older turns.
    ///
    /// This is a note for the user rather than part of the conversation: the
    /// summary itself is not a turn, and the turns it covers are unchanged.
    CompactionStarted { attempt: CompactionAttempt },

    /// The agent's view of the branch has been shortened; the summary is
    /// written and the run carries on.
    CompactionFinished,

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

/// Why the agent's view of the branch is being shortened.
///
/// The conversation itself is not shortened either way: it is the agent's view
/// of it that is, and this says which of the two occasions it is.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CompactionAttempt {
    /// The branch does not fit the model's window, so it is shortened before
    /// the run starts.
    Planned,
    /// The provider refused the request as too long, so the branch is
    /// shortened again and the run is tried once more.
    Retry,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The frontend mirrors these types by hand, so the wire format is a
    /// contract between the two sides and worth pinning.
    #[test]
    fn the_compaction_events_say_which_attempt_it_is() {
        let started = serde_json::to_string(&AgentEvent::CompactionStarted {
            attempt: CompactionAttempt::Planned,
        })
        .unwrap();

        assert_eq!(started, r#"{"type":"compactionStarted","attempt":"planned"}"#);

        let retried = serde_json::to_string(&AgentEvent::CompactionStarted {
            attempt: CompactionAttempt::Retry,
        })
        .unwrap();

        assert_eq!(retried, r#"{"type":"compactionStarted","attempt":"retry"}"#);

        let finished = serde_json::to_string(&AgentEvent::CompactionFinished).unwrap();

        assert_eq!(finished, r#"{"type":"compactionFinished"}"#);
    }
}
