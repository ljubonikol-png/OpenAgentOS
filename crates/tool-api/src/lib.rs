use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RiskClass {
    ReadOnly,
    ReversibleWrite,
    Destructive,
    Network,
    Credential,
    Privileged,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub risk: RiskClass,
    pub capabilities: Vec<String>,
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolOutcomeKind {
    Succeeded,
    Failed,
    Partial,
    Denied,
    TimedOut,
    Cancelled,
    Unavailable,
    InvalidInput,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolOutcome {
    pub kind: ToolOutcomeKind,
    pub output: Value,
    pub error: Option<String>,
    pub started_unix_ms: u128,
    pub finished_unix_ms: u128,
}

impl ToolOutcome {
    pub fn success(output: Value, started_unix_ms: u128, finished_unix_ms: u128) -> Self {
        Self {
            kind: ToolOutcomeKind::Succeeded,
            output,
            error: None,
            started_unix_ms,
            finished_unix_ms,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToolContext {
    pub task_id: String,
    pub cancellation_requested: bool,
    pub timeout: Option<Duration>,
}

#[async_trait]
pub trait ComputerTool: Send + Sync {
    fn descriptor(&self) -> ToolDescriptor;
    async fn execute(&self, input: Value, context: ToolContext) -> ToolOutcome;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn risk_classes_serialize_stably() {
        assert_eq!(
            serde_json::to_string(&RiskClass::ReadOnly).unwrap(),
            "\"read_only\""
        );
    }
}
