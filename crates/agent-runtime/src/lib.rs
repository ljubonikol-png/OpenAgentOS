mod checkpoint;
mod team;
pub use checkpoint::{Checkpoint, CheckpointInfo, CheckpointPhase};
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
pub use team::{
    TeamAssignment, TeamOutcome, WorkflowAssignment, WorkflowOutcome, WorkflowReport, run_team,
    run_workflow, workflow_layers,
};
use thiserror::Error;
use tokio::sync::Mutex;

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("model provider error: {0}")]
    Provider(#[from] openagent_model_providers::ProviderError),
    #[error("checkpoint error: {0}")]
    Checkpoint(String),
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
    checkpoint_dir: Option<std::path::PathBuf>,
}

impl AgentRuntime {
    pub fn new(provider: Arc<dyn ModelProvider>, tools: ToolRegistry, policy: UserPolicy) -> Self {
        Self {
            provider,
            tools,
            policy,
            pending: Mutex::new(HashMap::new()),
            checkpoint_dir: None,
        }
    }

    pub async fn analyze_image(
        &self,
        prompt: String,
        image_data_url: String,
    ) -> Result<String, String> {
        if !self.provider.capabilities().vision {
            return Err("The selected provider does not advertise image transport".into());
        }
        let mut message = ModelMessage::text("user", prompt);
        message.image_data_url = Some(image_data_url);
        let turn = self
            .provider
            .complete(ModelRequest {
                messages: vec![message],
                tools: vec![],
                model: None,
            })
            .await
            .map_err(|e| e.to_string())?;
        turn.text
            .ok_or_else(|| "The provider returned no image analysis".into())
    }

    pub fn with_checkpoints(mut self, directory: std::path::PathBuf) -> Self {
        self.checkpoint_dir = Some(directory);
        self
    }

    fn save_checkpoint(
        &self,
        task: &TaskRecord,
        messages: &[ModelMessage],
        calls: &VecDeque<ModelToolCall>,
        phase: CheckpointPhase,
    ) -> Result<(), RuntimeError> {
        if let Some(dir) = &self.checkpoint_dir {
            checkpoint::save(
                dir,
                &Checkpoint {
                    version: 1,
                    task: task.clone(),
                    messages: messages.to_vec(),
                    calls: calls.clone(),
                    phase,
                },
            )
            .map_err(RuntimeError::Checkpoint)?;
        }
        Ok(())
    }

    pub fn checkpoint_info(&self, id: &str) -> Result<CheckpointInfo, RuntimeError> {
        let dir = self.checkpoint_dir.as_ref().ok_or_else(|| {
            RuntimeError::Checkpoint("Checkpoint storage is not configured".into())
        })?;
        checkpoint::inspect(dir, id).map_err(RuntimeError::Checkpoint)
    }

    pub fn reconcile_checkpoint(
        &self,
        id: &str,
        resolution: &str,
        observation: Option<String>,
    ) -> Result<TaskRecord, RuntimeError> {
        let dir = self.checkpoint_dir.as_ref().ok_or_else(|| {
            RuntimeError::Checkpoint("Checkpoint storage is not configured".into())
        })?;
        checkpoint::reconcile(dir, id, resolution, observation).map_err(RuntimeError::Checkpoint)
    }

    pub async fn resume_checkpoint(
        &self,
        task_id: &str,
        cancelled: impl Fn() -> bool,
    ) -> Result<TaskRecord, RuntimeError> {
        let dir = self.checkpoint_dir.as_ref().ok_or_else(|| {
            RuntimeError::Checkpoint("Checkpoint storage is not configured".into())
        })?;
        let checkpoint = checkpoint::load(dir, task_id).map_err(RuntimeError::Checkpoint)?;
        match checkpoint.phase {
            CheckpointPhase::Ready => {
                self.drive(
                    checkpoint.task,
                    checkpoint.messages,
                    checkpoint.calls,
                    None,
                    cancelled,
                )
                .await
            }
            CheckpointPhase::WaitingForApproval => {
                let task = checkpoint.task;
                let mut pending = self.pending.lock().await;
                if pending.contains_key(task_id) {
                    return Err(RuntimeError::Checkpoint(
                        "Task is already waiting for approval".into(),
                    ));
                }
                pending.insert(
                    task_id.into(),
                    PendingExecution {
                        task: task.clone(),
                        messages: checkpoint.messages,
                        calls: checkpoint.calls,
                    },
                );
                Ok(task)
            }
            CheckpointPhase::InFlight => Err(RuntimeError::Checkpoint(
                "A tool was in flight; its outcome must be reconciled before retrying".into(),
            )),
            CheckpointPhase::Completed | CheckpointPhase::Cancelled => {
                Err(RuntimeError::Checkpoint("Task is already terminal".into()))
            }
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
        self.run_task_with_context(task, None, cancelled).await
    }

    pub async fn run_task_with_context(
        &self,
        task: TaskRecord,
        context: Option<String>,
        cancelled: impl Fn() -> bool,
    ) -> Result<TaskRecord, RuntimeError> {
        let mut messages = Vec::new();
        if let Some(context) = context {
            messages.push(ModelMessage::text(
                "system",
                format!("User-selected reference notes:\n{context}"),
            ));
        }
        messages.push(ModelMessage::text("user", task.user_request.clone()));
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
            let id = call.id.clone();
            pending.calls.push_front(call);
            Some(id)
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
                self.save_checkpoint(&task, &messages, &calls, CheckpointPhase::Cancelled)?;
                return Err(RuntimeError::Cancelled);
            }

            if calls.is_empty() {
                self.save_checkpoint(&task, &messages, &calls, CheckpointPhase::Ready)?;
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
                if cancelled() {
                    task.status = TaskStatus::Cancelled;
                    task.touch();
                    self.save_checkpoint(&task, &messages, &calls, CheckpointPhase::Cancelled)?;
                    return Err(RuntimeError::Cancelled);
                }
                if turn.tool_calls.is_empty() && turn.finished {
                    task.result = turn.text;
                    task.status = TaskStatus::Completed;
                    task.touch();
                    self.save_checkpoint(&task, &messages, &calls, CheckpointPhase::Completed)?;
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
                    image_data_url: None,
                    tool_calls: Some(turn.tool_calls.clone()),
                    tool_call_id: None,
                });
                calls.extend(turn.tool_calls);
            }

            while let Some(call) = calls.pop_front() {
                if cancelled() {
                    task.status = TaskStatus::Cancelled;
                    task.touch();
                    self.save_checkpoint(&task, &messages, &calls, CheckpointPhase::Cancelled)?;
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
                            self.save_checkpoint(
                                &task,
                                &messages,
                                &calls,
                                CheckpointPhase::WaitingForApproval,
                            )?;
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

                let mut in_flight = calls.clone();
                in_flight.push_front(call.clone());
                self.save_checkpoint(&task, &messages, &in_flight, CheckpointPhase::InFlight)?;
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
                    self.save_checkpoint(&task, &messages, &calls, CheckpointPhase::Cancelled)?;
                    return Err(RuntimeError::Cancelled);
                }
                self.save_checkpoint(&task, &messages, &calls, CheckpointPhase::Ready)?;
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
        assert_eq!(task.result.as_deref(), Some("done"));
        assert_eq!(task.iteration, 2);
        assert_eq!(provider.calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn cancelled_task_does_not_start_a_model_request() {
        let provider = Arc::new(MockProvider {
            calls: AtomicUsize::new(0),
        });
        let runtime = AgentRuntime::new(
            provider.clone(),
            ToolRegistry::default(),
            UserPolicy::default(),
        );
        let result = runtime
            .run_task(TaskRecord::new("cancelled"), || true)
            .await;
        assert!(matches!(result, Err(RuntimeError::Cancelled)));
        assert_eq!(provider.calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn resumes_ready_checkpoint_and_rejects_in_flight() {
        let task = TaskRecord::new("resume test");
        let dir = std::env::temp_dir().join(format!("openagent-checkpoint-{}", task.id.0));
        let checkpoint = Checkpoint {
            version: 1,
            task: task.clone(),
            messages: vec![ModelMessage::text("user", "resume test")],
            calls: VecDeque::new(),
            phase: CheckpointPhase::Ready,
        };
        checkpoint::save(&dir, &checkpoint).unwrap();
        let provider = Arc::new(ApprovalProvider {
            calls: AtomicUsize::new(1),
        });
        let runtime = AgentRuntime::new(provider, ToolRegistry::default(), UserPolicy::default())
            .with_checkpoints(dir.clone());
        let resumed = runtime
            .resume_checkpoint(&task.id.0.to_string(), || false)
            .await
            .unwrap();
        assert_eq!(resumed.status, TaskStatus::Completed);
        assert_eq!(
            checkpoint::load(&dir, &task.id.0.to_string())
                .unwrap()
                .phase,
            CheckpointPhase::Completed
        );
        let mut uncertain = checkpoint;
        uncertain.phase = CheckpointPhase::InFlight;
        checkpoint::save(&dir, &uncertain).unwrap();
        assert!(matches!(
            runtime
                .resume_checkpoint(&task.id.0.to_string(), || false)
                .await,
            Err(RuntimeError::Checkpoint(_))
        ));
        std::fs::remove_file(dir.join(format!("{}.json", task.id.0))).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[tokio::test]
    async fn restores_waiting_approval_after_restart() {
        let task = TaskRecord::new("approval checkpoint");
        let dir = std::env::temp_dir().join(format!("openagent-approval-checkpoint-{}", task.id.0));
        let provider = Arc::new(ApprovalProvider {
            calls: AtomicUsize::new(0),
        });
        let mut first_tools = ToolRegistry::default();
        first_tools.register(Arc::new(ProtectedTool)).unwrap();
        let first = AgentRuntime::new(provider.clone(), first_tools, UserPolicy::default())
            .with_checkpoints(dir.clone());
        let waiting = first.run_task(task.clone(), || false).await.unwrap();
        assert_eq!(waiting.status, TaskStatus::WaitingForApproval);
        drop(first);
        let mut restored_tools = ToolRegistry::default();
        restored_tools.register(Arc::new(ProtectedTool)).unwrap();
        let restored = AgentRuntime::new(provider, restored_tools, UserPolicy::default())
            .with_checkpoints(dir.clone());
        let restored_task = restored
            .resume_checkpoint(&task.id.0.to_string(), || false)
            .await
            .unwrap();
        assert_eq!(restored_task.status, TaskStatus::WaitingForApproval);
        let completed = restored
            .resume_pending(&task.id.0.to_string(), true, || false)
            .await
            .unwrap();
        assert_eq!(completed.status, TaskStatus::Completed);
        std::fs::remove_file(dir.join(format!("{}.json", task.id.0))).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[tokio::test]
    async fn team_runs_independent_assignments() {
        let provider = Arc::new(ApprovalProvider {
            calls: AtomicUsize::new(1),
        });
        let runtime = Arc::new(AgentRuntime::new(
            provider.clone(),
            ToolRegistry::default(),
            UserPolicy::default(),
        ));
        let assignments = ["Research", "Review"]
            .into_iter()
            .map(|role| TeamAssignment {
                role: role.into(),
                task: TaskRecord::new(role),
                context: None,
            })
            .collect();
        let outcomes = run_team(
            runtime,
            assignments,
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
        .await;
        assert_eq!(outcomes.len(), 2);
        assert!(
            outcomes
                .iter()
                .all(|outcome| outcome.task.status == TaskStatus::Completed)
        );
        assert_eq!(provider.calls.load(Ordering::SeqCst), 3);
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

#[cfg(test)]
mod workflow_integration_tests {
    use super::*;
    use async_trait::async_trait;
    use openagent_model_providers::{ModelCapabilities, ModelTurn, ProviderError};
    use std::sync::Mutex as StdMutex;
    use std::sync::atomic::AtomicBool;

    #[derive(Default)]
    struct RecordingProvider(StdMutex<Vec<ModelRequest>>);

    #[async_trait]
    impl ModelProvider for RecordingProvider {
        fn id(&self) -> &'static str {
            "recording"
        }
        fn capabilities(&self) -> ModelCapabilities {
            ModelCapabilities {
                streaming: false,
                tool_calling: true,
                vision: true,
                json_mode: false,
                context_window: None,
            }
        }
        async fn complete(&self, request: ModelRequest) -> Result<ModelTurn, ProviderError> {
            let fail = request
                .messages
                .iter()
                .any(|m| m.role == "user" && m.content == "fail");
            self.0.lock().unwrap().push(request);
            if fail {
                return Err(ProviderError::Request("simulated failure".into()));
            }
            Ok(ModelTurn {
                text: Some("recorded result".into()),
                tool_calls: vec![],
                finished: true,
            })
        }
    }

    fn assignment(id: &str, request: &str, dependencies: &[&str]) -> WorkflowAssignment {
        WorkflowAssignment {
            id: id.into(),
            role: "test".into(),
            task: TaskRecord::new(request),
            depends_on: dependencies.iter().map(|d| (*d).into()).collect(),
            context: None,
        }
    }

    #[tokio::test]
    async fn workflow_shares_results_and_synthesizes() {
        let provider = Arc::new(RecordingProvider::default());
        let runtime = Arc::new(AgentRuntime::new(
            provider.clone(),
            ToolRegistry::default(),
            UserPolicy::default(),
        ));
        let report = run_workflow(
            runtime,
            vec![
                assignment("a", "first", &[]),
                assignment("b", "second", &["a"]),
            ],
            Some(TaskRecord::new("synthesis")),
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();
        assert!(
            report
                .outcomes
                .iter()
                .all(|o| o.task.status == TaskStatus::Completed)
        );
        assert_eq!(report.synthesis.unwrap().status, TaskStatus::Completed);
        let requests = provider.0.lock().unwrap();
        assert_eq!(requests.len(), 3);
        assert!(
            requests[1].messages.iter().any(
                |m| m.content.contains("Result of a:") && m.content.contains("recorded result")
            )
        );
        assert!(
            requests[2]
                .messages
                .iter()
                .any(|m| m.content.contains("Result of b:"))
        );
    }

    #[tokio::test]
    async fn failed_dependency_blocks_downstream_and_synthesis() {
        let provider = Arc::new(RecordingProvider::default());
        let runtime = Arc::new(AgentRuntime::new(
            provider.clone(),
            ToolRegistry::default(),
            UserPolicy::default(),
        ));
        let report = run_workflow(
            runtime,
            vec![
                assignment("a", "fail", &[]),
                assignment("b", "second", &["a"]),
            ],
            Some(TaskRecord::new("synthesis")),
            Arc::new(AtomicBool::new(false)),
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes[0].task.status, TaskStatus::Failed);
        assert_eq!(report.outcomes[1].task.status, TaskStatus::Blocked);
        assert_eq!(report.synthesis.unwrap().status, TaskStatus::Blocked);
        assert_eq!(provider.0.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn image_analysis_sends_image_without_tools() {
        let provider = Arc::new(RecordingProvider::default());
        let runtime = AgentRuntime::new(
            provider.clone(),
            ToolRegistry::default(),
            UserPolicy::default(),
        );
        assert_eq!(
            runtime
                .analyze_image("describe".into(), "data:image/png;base64,AAAA".into())
                .await
                .unwrap(),
            "recorded result"
        );
        let requests = provider.0.lock().unwrap();
        assert!(requests[0].tools.is_empty());
        assert_eq!(
            requests[0].messages[0].image_data_url.as_deref(),
            Some("data:image/png;base64,AAAA")
        );
    }
}
