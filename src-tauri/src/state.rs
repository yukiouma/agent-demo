use std::collections::HashMap;
use std::sync::Mutex;

use tokio_util::sync::CancellationToken;

use crate::client::ServerClient;
use crate::config::Config;
use crate::tasks::TaskRegistry;

/// The app's shared state.
pub struct AppState {
    pub config: Config,
    pub server: ServerClient,
    pub tasks: TaskRegistry,
    /// One cancellation token per running conversation.
    runs: Mutex<HashMap<String, CancellationToken>>,
    /// What each conversation's requests carry beyond their text.
    ///
    /// It is the tool schemas and the tokeniser's slack: neither is in the
    /// messages, and the first measurement is the only way to know what they
    /// cost. A conversation that has not run yet has no overhead, and its
    /// first estimate is short by that much.
    overheads: Mutex<HashMap<String, u64>>,
}

impl AppState {
    pub fn new(config: Config, server: ServerClient) -> Self {
        Self {
            config,
            server,
            tasks: TaskRegistry::default(),
            runs: Mutex::new(HashMap::new()),
            overheads: Mutex::new(HashMap::new()),
        }
    }

    /// What a conversation's requests carry beyond their text.
    pub fn overhead(&self, conversation_id: &str) -> u64 {
        self.overheads
            .lock()
            .expect("overheads poisoned")
            .get(conversation_id)
            .copied()
            .unwrap_or(0)
    }

    /// Records what a conversation's requests carried beyond their text.
    pub fn set_overhead(&self, conversation_id: &str, overhead: u64) {
        self.overheads
            .lock()
            .expect("overheads poisoned")
            .insert(conversation_id.to_string(), overhead);
    }

    /// Registers a run and hands back the token that stops it.
    pub fn start_run(&self, conversation_id: &str) -> CancellationToken {
        let token = CancellationToken::new();
        self.runs
            .lock()
            .expect("runs poisoned")
            .insert(conversation_id.to_string(), token.clone());
        token
    }

    pub fn finish_run(&self, conversation_id: &str) {
        self.runs
            .lock()
            .expect("runs poisoned")
            .remove(conversation_id);
    }

    pub fn cancel_run(&self, conversation_id: &str) {
        let token = self
            .runs
            .lock()
            .expect("runs poisoned")
            .get(conversation_id)
            .cloned();

        if let Some(token) = token {
            token.cancel();
        }
    }
}
