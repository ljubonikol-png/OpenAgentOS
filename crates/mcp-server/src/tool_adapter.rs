use openagent_policy_engine::{Decision, UserPolicy};
use openagent_tool_api::{ToolContext, ToolOutcome};
use openagent_tool_host::ToolRegistry;
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone)]
pub struct McpToolAdapter {
    registry: Arc<ToolRegistry>,
    policy: Arc<UserPolicy>,
}

#[derive(Debug)]
pub enum DispatchResult {
    Completed(ToolOutcome),
    Denied,
    ApprovalRequired,
    ToolNotFound,
    InvalidArguments,
}

impl McpToolAdapter {
    pub fn new(registry: Arc<ToolRegistry>, policy: Arc<UserPolicy>) -> Self {
        Self { registry, policy }
    }

    pub async fn dispatch(
        &self,
        name: &str,
        arguments: Value,
        context: ToolContext,
    ) -> DispatchResult {
        let Some(tool) = self.registry.get(name) else {
            return DispatchResult::ToolNotFound;
        };
        if !arguments.is_object() {
            return DispatchResult::InvalidArguments;
        }
        match self.policy.evaluate(&tool.descriptor()).decision {
            Decision::Deny => DispatchResult::Denied,
            Decision::Ask => DispatchResult::ApprovalRequired,
            Decision::Allow => DispatchResult::Completed(tool.execute(arguments, context).await),
        }
    }
}
#[cfg(test)]
mod adapter_security_tests {
    use super::*;
    use async_trait::async_trait;
    use openagent_tool_api::{ComputerTool, RiskClass, ToolDescriptor, ToolOutcome};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TestTool {
        calls: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl ComputerTool for TestTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "test.action".into(),
                description: "Test action".into(),
                input_schema: json!({"type":"object"}),
                risk: RiskClass::Privileged,
                capabilities: vec![],
                timeout_ms: None,
            }
        }
        async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
            self.calls.fetch_add(1, Ordering::SeqCst);
            ToolOutcome::success(input, 1, 2)
        }
    }

    fn setup(decision: Decision) -> (McpToolAdapter, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut registry = ToolRegistry::default();
        registry
            .register(Arc::new(TestTool {
                calls: calls.clone(),
            }))
            .unwrap();
        let policy = UserPolicy {
            rules: vec![],
            default_decision: Some(decision),
        };
        (
            McpToolAdapter::new(Arc::new(registry), Arc::new(policy)),
            calls,
        )
    }

    fn context() -> ToolContext {
        ToolContext {
            task_id: "security-test".into(),
            cancellation_requested: false,
            timeout: None,
        }
    }

    #[tokio::test]
    async fn allow_executes_tool() {
        let (adapter, calls) = setup(Decision::Allow);
        assert!(matches!(
            adapter.dispatch("test.action", json!({}), context()).await,
            DispatchResult::Completed(_)
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn deny_never_executes_tool() {
        let (adapter, calls) = setup(Decision::Deny);
        assert!(matches!(
            adapter.dispatch("test.action", json!({}), context()).await,
            DispatchResult::Denied
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn ask_never_executes_without_approval() {
        let (adapter, calls) = setup(Decision::Ask);
        assert!(matches!(
            adapter.dispatch("test.action", json!({}), context()).await,
            DispatchResult::ApprovalRequired
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn unknown_tool_is_rejected() {
        let (adapter, calls) = setup(Decision::Allow);
        assert!(matches!(
            adapter.dispatch("missing.tool", json!({}), context()).await,
            DispatchResult::ToolNotFound
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn invalid_arguments_are_rejected() {
        let (adapter, calls) = setup(Decision::Allow);
        assert!(matches!(
            adapter.dispatch("test.action", json!([]), context()).await,
            DispatchResult::InvalidArguments
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}

pub struct AdapterEchoTool;

#[async_trait::async_trait]
impl openagent_tool_api::ComputerTool for AdapterEchoTool {
    fn descriptor(&self) -> openagent_tool_api::ToolDescriptor {
        openagent_tool_api::ToolDescriptor {
            name: "adapter.echo".into(),
            description: "Return supplied JSON without Windows operations".into(),
            input_schema: serde_json::json!({"type":"object"}),
            risk: openagent_tool_api::RiskClass::ReadOnly,
            capabilities: vec![],
            timeout_ms: Some(1000),
        }
    }
    async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
        ToolOutcome::success(input, 0, 0)
    }
}
