use anyhow::Context;
use server::envfile::EnvFile;

#[derive(Debug, Clone)]
pub struct Config {
    /// Where the axum server is listening.
    pub server_url: String,
    /// The Anthropic-compatible endpoint. In this demo that is Ollama.
    pub anthropic_base_url: String,
    /// Ollama ignores credentials, but rig requires one.
    pub anthropic_api_key: String,
    /// The model used when a conversation does not pick one.
    pub default_model: String,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        // The `.env` file wins over the inherited environment, so a shell
        // that exports ANTHROPIC_BASE_URL for some other tool cannot
        // redirect the app.
        let env = EnvFile::load();

        let server_url = env.get_or("SERVER_URL", "http://127.0.0.1:3100");

        let anthropic_base_url =
            env.get_or("ANTHROPIC_BASE_URL", "http://localhost:11434");

        // The draft names ANTHROPIC_API_KEY; the checked-in .env carries
        // ANTHROPIC_AUTH_TOKEN. Accept either.
        let anthropic_api_key = env
            .get("ANTHROPIC_API_KEY")
            .or_else(|| env.get("ANTHROPIC_AUTH_TOKEN"))
            .unwrap_or_else(|| "ollama".to_string());

        let default_model = env.get_or("ANTHROPIC_MODEL", "gpt-oss:20b");

        Ok(Self {
            server_url: server_url.trim_end_matches('/').to_string(),
            anthropic_base_url,
            anthropic_api_key,
            default_model,
        })
    }
}

/// Reads a variable, reporting a clear error when it is missing.
pub fn required(name: &str) -> anyhow::Result<String> {
    EnvFile::load()
        .get(name)
        .with_context(|| format!("{name} is not set in .env"))
}
