use crate::mcp_profiles::McpProfile;
use async_trait::async_trait;
use openagent_core::unix_ms;
use openagent_tool_api::{
    ComputerTool, RiskClass, ToolContext, ToolDescriptor, ToolOutcome, ToolOutcomeKind,
};
use openagent_tool_host::ToolRegistry;
use serde_json::Value;
use std::sync::Arc;

struct RemoteTool {
    endpoint: String,
    remote_name: String,
    descriptor: ToolDescriptor,
}

#[async_trait]
impl ComputerTool for RemoteTool {
    fn descriptor(&self) -> ToolDescriptor {
        self.descriptor.clone()
    }

    async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
        let started = unix_ms();
        let Some(arguments) = input.as_object().cloned() else {
            return ToolOutcome {
                kind: ToolOutcomeKind::InvalidInput,
                output: Value::Null,
                error: Some("Tool arguments must be a JSON object".into()),
                started_unix_ms: started,
                finished_unix_ms: unix_ms(),
            };
        };
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(60),
            openagent_mcp::call_http(&self.endpoint, self.remote_name.clone(), arguments),
        )
        .await;
        match result {
            Ok(Ok(output))
                if !output
                    .get("isError")
                    .and_then(Value::as_bool)
                    .unwrap_or(false) =>
            {
                ToolOutcome::success(output, started, unix_ms())
            }
            Ok(Ok(output)) => ToolOutcome {
                kind: ToolOutcomeKind::Failed,
                output,
                error: Some("Remote MCP tool reported an error".into()),
                started_unix_ms: started,
                finished_unix_ms: unix_ms(),
            },
            Ok(Err(error)) => ToolOutcome {
                kind: ToolOutcomeKind::Failed,
                output: Value::Null,
                error: Some(error),
                started_unix_ms: started,
                finished_unix_ms: unix_ms(),
            },
            Err(_) => ToolOutcome {
                kind: ToolOutcomeKind::TimedOut,
                output: Value::Null,
                error: Some("MCP call timed out; outcome is unknown".into()),
                started_unix_ms: started,
                finished_unix_ms: unix_ms(),
            },
        }
    }
}

// Stable names keep checkpoint tool calls associated with the same profile and remote tool.
fn local_name(profile: &McpProfile, remote: &str) -> String {
    let input = format!("{}:{}", profile.id.0, remote);
    let hash = input.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    format!("mcp_{hash:016x}")
}

pub async fn register_profiles(
    registry: &mut ToolRegistry,
    profiles: Vec<McpProfile>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    for profile in profiles {
        let discovery = tokio::time::timeout(
            std::time::Duration::from_secs(20),
            openagent_mcp::discover_http(&profile.endpoint),
        )
        .await;
        let schemas = match discovery {
            Ok(Ok(info)) => info.schemas,
            Ok(Err(error)) => {
                warnings.push(format!("{}: {error}", profile.name));
                continue;
            }
            Err(_) => {
                warnings.push(format!("{}: discovery timed out", profile.name));
                continue;
            }
        };
        for schema in schemas {
            let Some(name) = schema.get("name").and_then(Value::as_str) else {
                warnings.push(format!("{}: tool name missing", profile.name));
                continue;
            };
            let Some(input_schema) = schema.get("inputSchema").filter(|v| v.is_object()) else {
                warnings.push(format!("{} / {name}: input schema missing", profile.name));
                continue;
            };
            let description = schema
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("");
            let tool = RemoteTool {
                endpoint: profile.endpoint.clone(),
                remote_name: name.into(),
                descriptor: ToolDescriptor {
                    name: local_name(&profile, name),
                    description: format!("MCP {} / {name}: {description}", profile.name),
                    input_schema: input_schema.clone(),
                    risk: RiskClass::Privileged,
                    capabilities: vec![format!("mcp:{}", profile.id.0)],
                    timeout_ms: Some(60_000),
                },
            };
            if let Err(error) = registry.register(Arc::new(tool)) {
                warnings.push(format!("{} / {name}: {error}", profile.name));
            }
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use openagent_core::TaskId;
    #[test]
    fn tool_names_are_stable_and_profile_scoped() {
        let profile = McpProfile {
            id: TaskId::new(),
            name: "one".into(),
            endpoint: "https://example.com/mcp".into(),
        };
        let other = McpProfile {
            id: TaskId::new(),
            ..profile.clone()
        };
        assert_eq!(local_name(&profile, "read"), local_name(&profile, "read"));
        assert_ne!(local_name(&profile, "read"), local_name(&other, "read"));
        assert_ne!(local_name(&profile, "read"), local_name(&profile, "write"));
    }
}

#[cfg(test)]
mod agent_integration_tests {
    use super::*;
    use async_trait::async_trait;
    use openagent_agent_runtime::AgentRuntime;
    use openagent_core::{TaskId, TaskRecord, TaskStatus};
    use openagent_model_providers::{
        ModelCapabilities, ModelProvider, ModelRequest, ModelToolCall, ModelTurn, ProviderError,
    };
    use openagent_policy_engine::UserPolicy;
    use rmcp::{
        tool, tool_router,
        transport::streamable_http_server::{
            StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
        },
    };
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Clone)]
    struct LocalServer;
    #[tool_router(server_handler)]
    impl LocalServer {
        #[tool(description = "Return a local test value.")]
        fn local_value(&self) -> String {
            "local-result".into()
        }
    }

    struct MockModel {
        tool: String,
        calls: AtomicUsize,
    }
    #[async_trait]
    impl ModelProvider for MockModel {
        fn id(&self) -> &'static str {
            "mock"
        }
        fn capabilities(&self) -> ModelCapabilities {
            ModelCapabilities {
                streaming: false,
                tool_calling: true,
                vision: false,
                json_mode: false,
                context_window: None,
            }
        }
        async fn complete(&self, request: ModelRequest) -> Result<ModelTurn, ProviderError> {
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                Ok(ModelTurn {
                    text: None,
                    tool_calls: vec![ModelToolCall {
                        id: "call-1".into(),
                        name: self.tool.clone(),
                        arguments: json!({}),
                    }],
                    finished: false,
                })
            } else {
                assert!(
                    request
                        .messages
                        .iter()
                        .any(|m| m.role == "tool" && m.content.contains("local-result")),
                    "messages: {:?}",
                    request.messages
                );
                Ok(ModelTurn {
                    text: Some("done".into()),
                    tool_calls: vec![],
                    finished: true,
                })
            }
        }
    }

    #[tokio::test]
    async fn registered_http_tool_runs_after_approval() {
        let config = StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true);
        let service = StreamableHttpService::new(
            || Ok(LocalServer),
            LocalSessionManager::default().into(),
            config,
        );
        let app = axum::Router::new().route_service("/mcp", service);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut registry = ToolRegistry::default();
        let warnings = register_profiles(
            &mut registry,
            vec![McpProfile {
                id: TaskId::new(),
                name: "local-test".into(),
                endpoint: format!("http://{address}/mcp"),
            }],
        )
        .await;
        assert!(warnings.is_empty(), "{warnings:?}");
        let name = registry.descriptors().remove(0).name;
        let model = Arc::new(MockModel {
            tool: name,
            calls: AtomicUsize::new(0),
        });
        let runtime = AgentRuntime::new(model, registry, UserPolicy::default());
        let task = runtime
            .run_task(TaskRecord::new("Call the local test tool"), || false)
            .await
            .unwrap();
        assert_eq!(task.status, TaskStatus::WaitingForApproval);
        let result = runtime
            .resume_pending(&task.id.0.to_string(), true, || false)
            .await
            .unwrap();
        assert_eq!(result.status, TaskStatus::Completed);
        assert_eq!(result.result.as_deref(), Some("done"));
        server.abort();
    }
}
