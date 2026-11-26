use rig::core::completion::message::ToolName;
use rig::core::tool::{DynamicTool, ToolExecutionError, ToolOutput};
use rig::rig_tool;
use serde_json::Value;

use crate::config::Config;
use crate::tasks::TaskRegistry;

/// The current time, as an RFC 3339 timestamp.
#[rig_tool(description = "Get the current date and time as an RFC 3339 timestamp")]
pub fn current_timestamp() -> Result<String, ToolExecutionError> {
    Ok(chrono::Utc::now().to_rfc3339())
}

/// Add two numbers.
#[rig_tool(description = "Add two numbers together")]
pub fn sum(a: f64, b: f64) -> Result<Value, ToolExecutionError> {
    Ok(serde_json::json!({ "sum": a + b }))
}

/// Subtract the second number from the first.
#[rig_tool(description = "Subtract the second number from the first")]
pub fn subtract(a: f64, b: f64) -> Result<Value, ToolExecutionError> {
    Ok(serde_json::json!({ "difference": a - b }))
}

fn tool_name(name: &str) -> ToolName {
    ToolName::new(name).expect("tool names are not empty")
}

/// Starts a background job and returns its id.
pub fn start_task_tool(registry: TaskRegistry) -> DynamicTool {
    DynamicTool::new(
        tool_name("start_task"),
        "Start a long-running background job. Returns a task id that can be polled with check_task.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "kind": {
                    "type": "string",
                    "enum": ["sleep", "count_primes"],
                    "description": "Which kind of job to run."
                },
                "milliseconds": {
                    "type": "integer",
                    "description": "For a sleep job: how long to wait, in milliseconds."
                },
                "limit": {
                    "type": "integer",
                    "description": "For a count_primes job: the number of primes to count up to."
                }
            },
            "required": ["kind"]
        }),
        move |arguments| {
            let registry = registry.clone();
            Box::pin(async move {
                let kind = arguments
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let arguments = arguments.clone();
                let job_kind = kind.clone();

                let task_id =
                    registry.start(&kind, async move { run_task(&job_kind, arguments).await });

                Ok(ToolOutput::json(serde_json::json!({
                    "task_id": task_id,
                    "kind": kind,
                    "status": "running",
                })))
            })
        },
    )
}

/// Polls a background job and collects its result.
pub fn check_task_tool(registry: TaskRegistry) -> DynamicTool {
    DynamicTool::new(
        tool_name("check_task"),
        "Check a background task's status and collect its result once it has finished.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "task_id": {
                    "type": "string",
                    "description": "The id returned by start_task."
                }
            },
            "required": ["task_id"]
        }),
        move |arguments| {
            let registry = registry.clone();
            Box::pin(async move {
                let task_id = arguments
                    .get("task_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();

                // Wait a little before answering, so a model that polls in a
                // loop does not spin.
                let entry = registry
                    .wait_for(&task_id, std::time::Duration::from_secs(5))
                    .await;

                match entry {
                    Some(entry) => Ok(ToolOutput::json(entry.to_json())),
                    None => Ok(ToolOutput::json(serde_json::json!({
                        "task_id": task_id,
                        "status": "unknown",
                        "error": "no such task; it was probably started before the app was restarted",
                    }))),
                }
            })
        },
    )
}

/// Runs a nested agent on a task.
pub fn spawn_subagent_tool(
    config: Config,
    model_id: String,
    system_prompt: String,
    registry: TaskRegistry,
) -> DynamicTool {
    DynamicTool::new(
        tool_name("spawn_subagent"),
        "Run a nested agent on a task and collect its answer. The sub-agent cannot spawn further sub-agents.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "task": {
                    "type": "string",
                    "description": "What the sub-agent should do."
                }
            },
            "required": ["task"]
        }),
        move |arguments| {
            let config = config.clone();
            let model_id = model_id.clone();
            let system_prompt = system_prompt.clone();
            let registry = registry.clone();

            Box::pin(async move {
                let task = arguments
                    .get("task")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();

                match crate::agent::run_subagent(&config, &model_id, &system_prompt, &registry, &task)
                    .await
                {
                    Ok(result) => Ok(ToolOutput::json(result)),
                    Err(error) => Err(ToolExecutionError::other(error.to_string())),
                }
            })
        },
    )
}

/// The jobs the app knows how to run.
async fn run_task(kind: &str, arguments: Value) -> anyhow::Result<Value> {
    match kind {
        "sleep" => {
            let milliseconds = arguments
                .get("milliseconds")
                .and_then(Value::as_u64)
                .unwrap_or(1_000)
                .min(60_000);

            tokio::time::sleep(std::time::Duration::from_millis(milliseconds)).await;

            Ok(serde_json::json!({ "slept_ms": milliseconds }))
        }
        "count_primes" => {
            let limit = arguments
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(100_000)
                .min(2_000_000);

            let primes = tokio::task::spawn_blocking(move || count_primes(limit)).await?;

            Ok(serde_json::json!({ "limit": limit, "primes": primes }))
        }
        other => anyhow::bail!("unknown task kind: {other}"),
    }
}

/// Counts the primes below `limit` with a sieve.
fn count_primes(limit: u64) -> u64 {
    let limit = limit as usize;
    let mut sieve = vec![true; limit];
    sieve[0] = false;
    if limit > 1 {
        sieve[1] = false;
    }

    let mut factor = 2;
    while factor * factor < limit {
        if sieve[factor] {
            let mut multiple = factor * factor;
            while multiple < limit {
                sieve[multiple] = false;
                multiple += factor;
            }
        }
        factor += 1;
    }

    sieve.iter().filter(|prime| **prime).count() as u64
}
