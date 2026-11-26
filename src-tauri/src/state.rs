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
}

impl AppState {
    pub fn new(config: Config, server: ServerClient) -> Self {
        Self {
            config,
            server,
            tasks: TaskRegistry::default(),
            runs: Mutex::new(HashMap::new()),
        }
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
