use openagent_core::{TaskRecord, TaskStatus, unix_ms};
use openagent_model_providers::{ModelMessage, ModelProvider, ModelRequest};
use openagent_policy_engine::{Decision, UserPolicy};
use openagent_tool_api::{ToolContext, ToolOutcomeKind};
use openagent_tool_host::ToolRegistry;
use serde_json::{Value, json};
use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("model provider error: {0}")]
    Provider(#[from] openagent_model_providers::ProviderError),
    #[error("task was cancelled")]
    Cancelled,
}

pub struct AgentRuntime {
    pub provider: Arc<dyn ModelProvider>,
    pub tools: ToolRegistry,
    pub policy: UserPolicy,
}

impl AgentRuntime {
    pub fn new(provider: Arc<dyn ModelProvider>, tools: ToolRegistry, policy: UserPolicy) -> Self {
        Self {
            provider,
            tools,
            policy,
        }
    }

    /// Runs until the model finishes, the user cancels, a provider fails, or an
    /// approval boundary is reached. There is deliberately no command-count quota.
    pub async fn run_task(
        &self,
        mut task: TaskRecord,
        cancelled: impl Fn() -> bool,
    ) -> Result<TaskRecord, RuntimeError> {
        task.status = TaskStatus::Running;
        let mut messages = vec![ModelMessage {
            role: "user".into(),
            content: task.user_request.clone(),
        }];

        loop {
            if cancelled() {
                task.status = TaskStatus::Cancelled;
                task.touch();
                return Err(RuntimeError::Cancelled);
            }

            task.iteration = task.iteration.saturating_add(1);
            let schemas: Vec<Value> = self
                .tools
                .descriptors()
                .into_iter()
                .map(|tool| {
                    json!({
                        "name": tool.name,
                        "description": tool.description,
                        "input_schema": tool.input_schema,
                        "risk": tool.risk,
                        "capabilities": tool.capabilities
                    })
                })
                .collect();

            let turn = self
                .provider
                .complete(ModelRequest {
                    messages: messages.clone(),
                    tools: schemas,
                    model: None,
                })
                .await?;
            if let Some(text) = turn.text {
                messages.push(ModelMessage {
                    role: "assistant".into(),
                    content: text,
                });
            }

            if turn.tool_calls.is_empty() && turn.finished {
                task.status = TaskStatus::Completed;
                task.touch();
                return Ok(task);
            }

            if turn.tool_calls.is_empty() {
                // Provider returned a non-final assistant turn without a tool call.
                // Ask it to continue rather than silently marking the task complete.
                messages.push(ModelMessage {
                    role: "system".into(),
                    content: "Continue the task or explicitly report completion or a blocker."
                        .into(),
                });
                continue;
            }

            for call in turn.tool_calls {
                if cancelled() {
                    task.status = TaskStatus::Cancelled;
                    task.touch();
                    return Err(RuntimeError::Cancelled);
                }
                let Some(tool) = self.tools.get(&call.name) else {
                    messages.push(ModelMessage { role: "tool".into(), content: json!({"call_id":call.id,"tool":call.name,"status":"unavailable","error":"Tool is not registered"}).to_string() });
                    continue;
                };
                let descriptor = tool.descriptor();
                match self.policy.evaluate(&descriptor).decision {
                    Decision::Deny => {
                        messages.push(ModelMessage { role: "tool".into(), content: json!({"call_id":call.id,"tool":call.name,"status":"denied_by_user_policy"}).to_string() });
                    }
                    Decision::Ask => {
                        task.status = TaskStatus::WaitingForApproval;
                        task.touch();
                        // Approval continuation is persisted by the desktop/task store in a later increment.
                        return Ok(task);
                    }
                    Decision::Allow => {
                        let started = unix_ms();
                        let context = ToolContext {
                            task_id: task.id.0.to_string(),
                            cancellation_requested: false,
                            timeout: descriptor.timeout_ms.map(std::time::Duration::from_millis),
                        };
                        let outcome = tool.execute(call.arguments, context).await;
                        let success = matches!(outcome.kind, ToolOutcomeKind::Succeeded);
                        let payload = json!({
                            "call_id": call.id,
                            "tool": call.name,
                            "status": outcome.kind,
                            "output": outcome.output,
                            "error": outcome.error,
                            "started_unix_ms": if outcome.started_unix_ms == 0 { started } else { outcome.started_unix_ms },
                            "finished_unix_ms": outcome.finished_unix_ms
                        });
                        messages.push(ModelMessage {
                            role: "tool".into(),
                            content: payload.to_string(),
                        });
                        if !success && matches!(outcome.kind, ToolOutcomeKind::Cancelled) {
                            task.status = TaskStatus::Cancelled;
                            task.touch();
                            return Err(RuntimeError::Cancelled);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use openagent_model_providers::{ModelCapabilities, ModelTurn, ProviderError};
    use openagent_tool_api::{ComputerTool, RiskClass, ToolDescriptor, ToolOutcome};
    use serde_json::Value;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct MockProvider {
        calls: AtomicUsize,
    }
    #[async_trait]
    impl ModelProvider for MockProvider {
        fn id(&self) -> &'static str {
            "mock"
        }
        fn capabilities(&self) -> ModelCapabilities {
            ModelCapabilities {
                streaming: false,
                tool_calling: true,
                vision: false,
                json_mode: true,
                context_window: Some(4096),
            }
        }
        async fn complete(&self, _request: ModelRequest) -> Result<ModelTurn, ProviderError> {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(if n == 0 {
                ModelTurn {
                    text: None,
                    tool_calls: vec![openagent_model_providers::ModelToolCall {
                        id: "c1".into(),
                        name: "test.echo".into(),
                        arguments: json!({"value":"hello"}),
                    }],
                    finished: false,
                }
            } else {
                ModelTurn {
                    text: Some("done".into()),
                    tool_calls: vec![],
                    finished: true,
                }
            })
        }
    }

    struct EchoTool;
    #[async_trait]
    impl ComputerTool for EchoTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "test.echo".into(),
                description: "echo test input".into(),
                input_schema: json!({"type":"object"}),
                risk: RiskClass::ReadOnly,
                capabilities: vec!["test".into()],
                timeout_ms: Some(1000),
            }
        }
        async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
            ToolOutcome::success(input, unix_ms(), unix_ms())
        }
    }

    #[tokio::test]
    async fn runtime_executes_tool_then_finishes_without_fixed_iteration_quota() {
        let mut registry = ToolRegistry::default();
        registry.register(Arc::new(EchoTool)).unwrap();
        let provider = Arc::new(MockProvider {
            calls: AtomicUsize::new(0),
        });
        let runtime = AgentRuntime::new(provider.clone(), registry, UserPolicy::default());
        let task = runtime
            .run_task(TaskRecord::new("echo hello"), || false)
            .await
            .unwrap();
        assert_eq!(task.status, TaskStatus::Completed);
        assert_eq!(task.iteration, 2);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 2);
    }
}
