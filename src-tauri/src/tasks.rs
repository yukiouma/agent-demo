use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};

/// How a background task ended.
#[derive(Debug, Clone, PartialEq)]
pub enum TaskStatus {
    Running,
    Succeeded,
    Failed,
}

impl TaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskStatus::Running => "running",
            TaskStatus::Succeeded => "succeeded",
            TaskStatus::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TaskEntry {
    pub id: String,
    pub kind: String,
    pub status: TaskStatus,
    pub result: Option<serde_json::Value>,
    pub error: Option<String>,
    pub started_at: DateTime<Utc>,
}

impl TaskEntry {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "task_id": self.id,
            "kind": self.kind,
            "status": self.status.as_str(),
            "result": self.result,
            "error": self.error,
            "started_at": self.started_at.to_rfc3339(),
        })
    }
}

/// The registry of background tasks.
///
/// The registry lives in the desktop app, not on the server: a task dies with
/// the app, though its result survives because it is recorded as a part of the
/// agent turn.
#[derive(Clone, Default)]
pub struct TaskRegistry {
    inner: Arc<Mutex<HashMap<String, TaskEntry>>>,
}

impl TaskRegistry {
    /// Starts a background job and returns its id immediately.
    pub fn start<F>(&self, kind: &str, run: F) -> String
    where
        F: std::future::Future<Output = anyhow::Result<serde_json::Value>> + Send + 'static,
    {
        let id = uuid::Uuid::new_v4().to_string();

        {
            let mut guard = self.inner.lock().expect("task registry poisoned");
            guard.insert(
                id.clone(),
                TaskEntry {
                    id: id.clone(),
                    kind: kind.to_string(),
                    status: TaskStatus::Running,
                    result: None,
                    error: None,
                    started_at: Utc::now(),
                },
            );
        }

        let inner = self.inner.clone();
        let task_id = id.clone();

        tokio::spawn(async move {
            let outcome = run.await;
            let mut guard = inner.lock().expect("task registry poisoned");
            if let Some(entry) = guard.get_mut(&task_id) {
                match outcome {
                    Ok(value) => {
                        entry.status = TaskStatus::Succeeded;
                        entry.result = Some(value);
                    }
                    Err(error) => {
                        entry.status = TaskStatus::Failed;
                        entry.error = Some(error.to_string());
                    }
                }
            }
        });

        id
    }

    pub fn get(&self, id: &str) -> Option<TaskEntry> {
        self.inner
            .lock()
            .expect("task registry poisoned")
            .get(id)
            .cloned()
    }

    /// Waits up to `max_wait` for the task to finish, then reports whatever
    /// state it is in. The agent polls this, so it waits a little rather than
    /// returning "running" instantly and spinning.
    pub async fn wait_for(&self, id: &str, max_wait: std::time::Duration) -> Option<TaskEntry> {
        let deadline = tokio::time::Instant::now() + max_wait;

        loop {
            let entry = self.get(id)?;

            if entry.status != TaskStatus::Running {
                return Some(entry);
            }

            if tokio::time::Instant::now() >= deadline {
                return Some(entry);
            }

            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }
}
