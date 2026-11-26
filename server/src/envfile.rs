use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Reads the project's `.env` file.
///
/// The file wins over the inherited process environment: the app is
/// configured by the repository's `.env`, not by whatever the shell happens
/// to export. (A shell that exports `ANTHROPIC_BASE_URL` for some other
/// tool would otherwise silently redirect the app.)
#[derive(Debug, Default, Clone)]
pub struct EnvFile {
    values: HashMap<String, String>,
    /// Whether a `.env` file was actually found.
    found: bool,
}

impl EnvFile {
    /// Finds and loads the nearest `.env`, walking up from the working
    /// directory.
    pub fn load() -> Self {
        let mut values = HashMap::new();
        let mut found = false;

        if let Some(path) = find_env_file(Path::new(".")) {
            if let Ok(contents) = std::fs::read_to_string(&path) {
                values.extend(parse(&contents));
                found = true;
            }
        }

        Self { values, found }
    }

    /// The value for `key`.
    ///
    /// When a `.env` file exists it is the whole truth: the process
    /// environment is not consulted at all. Otherwise the environment is
    /// used, so the app can still run with values injected by a supervisor.
    pub fn get(&self, key: &str) -> Option<String> {
        if self.found {
            return self.values.get(key).cloned();
        }

        std::env::var(key).ok()
    }

    /// The value for `key`, or `fallback`.
    pub fn get_or(&self, key: &str, fallback: &str) -> String {
        self.get(key).unwrap_or_else(|| fallback.to_string())
    }
}

/// Finds the nearest `.env`, walking up from `start`.
fn find_env_file(start: &Path) -> Option<PathBuf> {
    let mut current = Some(start);

    while let Some(directory) = current {
        let candidate = directory.join(".env");
        if candidate.is_file() {
            return Some(candidate);
        }
        current = directory.parent();
    }

    None
}

/// Parses the `KEY=VALUE` lines of a `.env` file.
fn parse(contents: &str) -> HashMap<String, String> {
    let mut values = HashMap::new();

    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };

        let key = key.trim();
        if key.is_empty() {
            continue;
        }

        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .or_else(|| {
                value
                    .strip_prefix('\'')
                    .and_then(|value| value.strip_suffix('\''))
            })
            .unwrap_or(value);

        values.insert(key.to_string(), value.to_string());
    }

    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_quoted_and_commented_lines() {
        let parsed = parse(
            "# a comment\n\
             DATABASE_URL=postgres://localhost/agent_demo\n\
             ANTHROPIC_MODEL=\"gpt-oss:20b\"\n\
             QUOTED='single'\n\
             \n\
             export EXPORTED=yes\n\
             not a pair\n",
        );

        assert_eq!(
            parsed.get("DATABASE_URL").map(String::as_str),
            Some("postgres://localhost/agent_demo")
        );
        assert_eq!(
            parsed.get("ANTHROPIC_MODEL").map(String::as_str),
            Some("gpt-oss:20b")
        );
        assert_eq!(parsed.get("QUOTED").map(String::as_str), Some("single"));
        assert_eq!(parsed.get("EXPORTED").map(String::as_str), Some("yes"));
        assert!(!parsed.contains_key("not a pair"));
    }
}
