use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TaskId(pub Uuid);

impl TaskId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for TaskId {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Queued,
    Planning,
    Running,
    WaitingForApproval,
    Paused,
    Completed,
    Failed,
    Cancelled,
    Blocked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskRecord {
    pub id: TaskId,
    pub user_request: String,
    pub status: TaskStatus,
    pub created_unix_ms: u128,
    pub updated_unix_ms: u128,
    pub iteration: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
}

impl TaskRecord {
    pub fn new(user_request: impl Into<String>) -> Self {
        let now = unix_ms();
        Self {
            id: TaskId::new(),
            user_request: user_request.into(),
            status: TaskStatus::Queued,
            created_unix_ms: now,
            updated_unix_ms: now,
            iteration: 0,
            result: None,
        }
    }
    pub fn touch(&mut self) {
        self.updated_unix_ms = unix_ms();
    }
}

pub fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentEvent {
    TaskCreated {
        task_id: TaskId,
    },
    ModelRequestStarted {
        task_id: TaskId,
        iteration: u64,
    },
    ToolProposed {
        task_id: TaskId,
        tool_name: String,
        call_id: String,
    },
    ToolAuthorized {
        task_id: TaskId,
        tool_name: String,
        call_id: String,
    },
    ToolDenied {
        task_id: TaskId,
        tool_name: String,
        reason: String,
    },
    ToolCompleted {
        task_id: TaskId,
        tool_name: String,
        call_id: String,
        success: bool,
    },
    ObservationReturned {
        task_id: TaskId,
    },
    TaskStatusChanged {
        task_id: TaskId,
        status: TaskStatus,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn task_starts_queued_and_has_id() {
        let task = TaskRecord::new("test request");
        assert_eq!(task.status, TaskStatus::Queued);
        assert!(!task.id.0.is_nil());
        assert_eq!(task.user_request, "test request");
    }
}
