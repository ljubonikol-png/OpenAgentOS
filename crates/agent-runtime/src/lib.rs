use openagent_core::{TaskRecord, TaskStatus, unix_ms};
use openagent_model_providers::{ModelMessage, ModelProvider, ModelRequest, ModelToolCall};
use openagent_policy_engine::{Decision, UserPolicy};
use openagent_tool_api::{ToolContext, ToolOutcomeKind};
use openagent_tool_host::ToolRegistry;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};
use thiserror::Error;
use tokio::sync::Mutex;

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("model provider error: {0}")]
    Provider(#[from] openagent_model_providers::ProviderError),
    #[error("task was cancelled")]
    Cancelled,
    #[error("no pending approval exists for task {0}")]
    NoPendingApproval(String),
}

struct PendingExecution {
    task: TaskRecord,
    messages: Vec<ModelMessage>,
    calls: VecDeque<ModelToolCall>,
}

pub struct AgentRuntime {
    pub provider: Arc<dyn ModelProvider>,
    pub tools: ToolRegistry,
    pub policy: UserPolicy,
    pending: Mutex<HashMap<String, PendingExecution>>,
}

impl AgentRuntime {
    pub fn new(provider: Arc<dyn ModelProvider>, tools: ToolRegistry, policy: UserPolicy) -> Self {
        Self {
            provider,
            tools,
            policy,
            pending: Mutex::new(HashMap::new()),
        }
    }

    pub async fn pending_approval_ids(&self) -> Vec<String> {
        self.pending.lock().await.keys().cloned().collect()
    }

    pub async fn run_task(
        &self,
        task: TaskRecord,
        cancelled: impl Fn() -> bool,
    ) -> Result<TaskRecord, RuntimeError> {
        let messages = vec![ModelMessage::text("user", task.user_request.clone())];
        self.drive(task, messages, VecDeque::new(), None, cancelled)
            .await
    }

    /// Continue a task after an explicit user decision. The approved call is authorized
    /// exactly once; all subsequent calls are evaluated against policy again.
    pub async fn resume_pending(
        &self,
        task_id: &str,
        approve: bool,
        cancelled: impl Fn() -> bool,
    ) -> Result<TaskRecord, RuntimeError> {
        let key = task_id.to_string();
        let mut pending = self
            .pending
            .lock()
            .await
            .remove(&key)
            .ok_or_else(|| RuntimeError::NoPendingApproval(key.clone()))?;
        let call = pending
            .calls
            .pop_front()
            .ok_or_else(|| RuntimeError::NoPendingApproval(key.clone()))?;
        let approved_id = if approve {
            Some(call.id)
        } else {
            pending.messages.push(ModelMessage::tool_result(
                call.id,
                json!({"status":"denied_by_user"}).to_string(),
            ));
            None
        };
        self.drive(
            pending.task,
            pending.messages,
            pending.calls,
            approved_id,
            cancelled,
        )
        .await
    }

    async fn drive(
        &self,
        mut task: TaskRecord,
        mut messages: Vec<ModelMessage>,
        mut calls: VecDeque<ModelToolCall>,
        mut approved_call_id: Option<String>,
        cancelled: impl Fn() -> bool,
    ) -> Result<TaskRecord, RuntimeError> {
        task.status = TaskStatus::Running;
        loop {
            if cancelled() {
                task.status = TaskStatus::Cancelled;
                task.touch();
                return Err(RuntimeError::Cancelled);
            }

            if calls.is_empty() {
                task.iteration = task.iteration.saturating_add(1);
                let schemas:Vec<Value>=self.tools.descriptors().into_iter().map(|tool|json!({
                    "name":tool.name,"description":tool.description,"input_schema":tool.input_schema,
                    "risk":tool.risk,"capabilities":tool.capabilities
                })).collect();
                let turn = self
                    .provider
                    .complete(ModelRequest {
                        messages: messages.clone(),
                        tools: schemas,
                        model: None,
                    })
                    .await?;
                if turn.tool_calls.is_empty() && turn.finished {
                    if let Some(text) = turn.text {
                        messages.push(ModelMessage::text("assistant", text));
                    }
                    task.status = TaskStatus::Completed;
                    task.touch();
                    return Ok(task);
                }
                if turn.tool_calls.is_empty() {
                    if let Some(text) = turn.text {
                        messages.push(ModelMessage::text("assistant", text));
                    }
                    messages.push(ModelMessage::text(
                        "system",
                        "Continue the task or explicitly report completion or a blocker.",
                    ));
                    continue;
                }
                messages.push(ModelMessage {
                    role: "assistant".into(),
                    content: turn.text.unwrap_or_default(),
                    tool_calls: Some(turn.tool_calls.clone()),
                    tool_call_id: None,
                });
                calls.extend(turn.tool_calls);
            }

            while let Some(call) = calls.pop_front() {
                if cancelled() {
                    task.status = TaskStatus::Cancelled;
                    task.touch();
                    return Err(RuntimeError::Cancelled);
                }
                let Some(tool) = self.tools.get(&call.name) else {
                    messages.push(ModelMessage::tool_result(
                        call.id,
                        json!({"status":"unavailable","error":"Tool is not registered"})
                            .to_string(),
                    ));
                    continue;
                };
                let descriptor = tool.descriptor();
                let approved_once = approved_call_id.as_deref() == Some(call.id.as_str());
                if !approved_once {
                    match self.policy.evaluate(&descriptor).decision {
                        Decision::Deny => {
                            messages.push(ModelMessage::tool_result(
                                call.id,
                                json!({"status":"denied_by_user_policy"}).to_string(),
                            ));
                            continue;
                        }
                        Decision::Ask => {
                            calls.push_front(call);
                            task.status = TaskStatus::WaitingForApproval;
                            task.touch();
                            let key = task.id.0.to_string();
                            self.pending.lock().await.insert(
                                key,
                                PendingExecution {
                                    task: task.clone(),
                                    messages: messages.clone(),
                                    calls,
                                },
                            );
                            return Ok(task);
                        }
                        Decision::Allow => {}
                    }
                } else {
                    approved_call_id = None;
                }

                let started = unix_ms();
                let context = ToolContext {
                    task_id: task.id.0.to_string(),
                    cancellation_requested: false,
                    timeout: descriptor.timeout_ms.map(std::time::Duration::from_millis),
                };
                let outcome = tool.execute(call.arguments, context).await;
                let success = matches!(outcome.kind, ToolOutcomeKind::Succeeded);
                let payload = json!({
                    "status":outcome.kind,"output":outcome.output,"error":outcome.error,
                    "started_unix_ms":if outcome.started_unix_ms==0{started}else{outcome.started_unix_ms},
                    "finished_unix_ms":outcome.finished_unix_ms
                });
                messages.push(ModelMessage::tool_result(call.id, payload.to_string()));
                if !success && matches!(outcome.kind, ToolOutcomeKind::Cancelled) {
                    task.status = TaskStatus::Cancelled;
                    task.touch();
                    return Err(RuntimeError::Cancelled);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use openagent_model_providers::{ModelCapabilities, ModelToolCall, ModelTurn, ProviderError};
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
        async fn complete(&self, request: ModelRequest) -> Result<ModelTurn, ProviderError> {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                Ok(ModelTurn {
                    text: None,
                    tool_calls: vec![ModelToolCall {
                        id: "c1".into(),
                        name: "test.echo".into(),
                        arguments: json!({"value":"hello"}),
                    }],
                    finished: false,
                })
            } else {
                assert!(
                    request
                        .messages
                        .iter()
                        .any(|m| m.role == "tool" && m.tool_call_id.as_deref() == Some("c1"))
                );
                Ok(ModelTurn {
                    text: Some("done".into()),
                    tool_calls: vec![],
                    finished: true,
                })
            }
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
    struct ProtectedTool;
    #[async_trait]
    impl ComputerTool for ProtectedTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "test.protected".into(),
                description: "approval test".into(),
                input_schema: json!({"type":"object"}),
                risk: RiskClass::Privileged,
                capabilities: vec!["test".into()],
                timeout_ms: Some(1000),
            }
        }
        async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
            ToolOutcome::success(json!({"executed":input}), unix_ms(), unix_ms())
        }
    }

    #[tokio::test]
    async fn runtime_executes_tool_then_finishes() {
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

    struct ApprovalProvider {
        calls: AtomicUsize,
    }
    #[async_trait]
    impl ModelProvider for ApprovalProvider {
        fn id(&self) -> &'static str {
            "approval-mock"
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
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                Ok(ModelTurn {
                    text: None,
                    tool_calls: vec![ModelToolCall {
                        id: "approval-call".into(),
                        name: "test.protected".into(),
                        arguments: json!({"x":1}),
                    }],
                    finished: false,
                })
            } else {
                Ok(ModelTurn {
                    text: Some("approved and complete".into()),
                    tool_calls: vec![],
                    finished: true,
                })
            }
        }
    }

    #[tokio::test]
    async fn approval_is_persisted_in_runtime_and_resumes_only_after_explicit_approval() {
        let mut registry = ToolRegistry::default();
        registry.register(Arc::new(ProtectedTool)).unwrap();
        let provider = Arc::new(ApprovalProvider {
            calls: AtomicUsize::new(0),
        });
        let runtime = AgentRuntime::new(provider, registry, UserPolicy::default());
        let task = runtime
            .run_task(TaskRecord::new("run protected action"), || false)
            .await
            .unwrap();
        assert_eq!(task.status, TaskStatus::WaitingForApproval);
        assert_eq!(
            runtime.pending_approval_ids().await,
            vec![task.id.0.to_string()]
        );
        let finished = runtime
            .resume_pending(&task.id.0.to_string(), true, || false)
            .await
            .unwrap();
        assert_eq!(finished.status, TaskStatus::Completed);
    }

    #[tokio::test]
    async fn denied_approval_does_not_execute_protected_tool() {
        let mut registry = ToolRegistry::default();
        registry.register(Arc::new(ProtectedTool)).unwrap();
        let provider = Arc::new(ApprovalProvider {
            calls: AtomicUsize::new(0),
        });
        let runtime = AgentRuntime::new(provider, registry, UserPolicy::default());
        let task = runtime
            .run_task(TaskRecord::new("deny protected action"), || false)
            .await
            .unwrap();
        let finished = runtime
            .resume_pending(&task.id.0.to_string(), false, || false)
            .await
            .unwrap();
        assert_eq!(finished.status, TaskStatus::Completed);
    }
}
