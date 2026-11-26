use anyhow::Context;

use crate::envfile::EnvFile;

pub struct Config {
    pub database_url: String,
    pub bind_addr: String,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let env = EnvFile::load();

        let database_url = env
            .get("DATABASE_URL")
            .context("DATABASE_URL is not set in .env")?;
        let bind_addr = env.get_or("BIND_ADDR", "0.0.0.0:3100");

        Ok(Self {
            database_url,
            bind_addr,
        })
    }
}
