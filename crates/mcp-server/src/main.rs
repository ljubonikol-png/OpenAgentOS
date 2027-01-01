use openagent_core::TaskRecord;
use rmcp::{
    RoleServer, ServerHandler, ServiceExt,
    handler::server::router::{prompt::PromptRouter, tool::ToolRouter},
    model::{
        ListResourcesResult, PaginatedRequestParams, PromptMessage, ReadResourceRequestParams,
        ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, Role,
        ServerCapabilities, ServerConfig,
    },
    prompt, prompt_handler, prompt_router,
    service::RequestContext,
    tool, tool_handler, tool_router,
    transport::stdio,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use serde_json::json;
use std::{collections::HashMap, path::PathBuf};

#[derive(Debug, serde::Deserialize, serde::Serialize, schemars::JsonSchema)]
struct AdapterDispatchRequest {
    name: String,
    arguments: serde_json::Value,
}

#[derive(Clone)]

struct OpenAgentServer {
    tool_router: ToolRouter<Self>,
    prompt_router: PromptRouter<Self>,
}

impl OpenAgentServer {
    fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
            prompt_router: Self::prompt_router(),
        }
    }
}

fn summarize(bytes: &[u8]) -> serde_json::Value {
    let mut tasks = HashMap::new();
    let mut invalid = 0usize;
    for line in bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        match serde_json::from_slice::<TaskRecord>(line) {
            Ok(task) => {
                tasks.insert(task.id.0, task.status);
            }
            Err(_) => {
                invalid += 1;
            }
        }
    }
    let mut counts = HashMap::<String, usize>::new();
    for status in tasks.values() {
        let name = serde_json::to_value(status)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        *counts.entry(name).or_default() += 1;
    }
    json!({"task_count": tasks.len(), "by_status": counts, "invalid_lines": invalid})
}

fn history_path() -> Result<PathBuf, String> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is unavailable")?;
    Ok(PathBuf::from(root)
        .join("OpenAgentOS")
        .join("history.jsonl"))
}

#[tool_router]
impl OpenAgentServer {
    #[tool(description = "Report MCP adapter availability without executing Windows tools.")]
    fn adapter_health(&self) -> String {
        json!({"adapter":"registered","execution_enabled":false}).to_string()
    }
    #[tool(description = "Dispatch a registered tool through the policy-enforced adapter.")]
    async fn adapter_dispatch(
        &self,
        rmcp::handler::server::wrapper::Parameters(request): rmcp::handler::server::wrapper::Parameters<AdapterDispatchRequest>,
    ) -> String {
        use openagent_mcp::tool_adapter::{DispatchResult, McpToolAdapter};
        use openagent_policy_engine::UserPolicy;
        use openagent_tool_api::ToolContext;
        use openagent_tool_host::ToolRegistry;
        use std::sync::Arc;
        let adapter = McpToolAdapter::new(
            Arc::new({
                let mut registry = ToolRegistry::default();
                registry
                    .register(Arc::new(openagent_mcp::tool_adapter::AdapterEchoTool))
                    .expect("Echo registration failed");
                registry
            }),
            Arc::new(UserPolicy::default()),
        );
        let result = adapter
            .dispatch(
                &request.name,
                request.arguments,
                ToolContext {
                    task_id: "mcp-dispatch".into(),
                    cancellation_requested: false,
                    timeout: None,
                },
            )
            .await;
        match result {
            DispatchResult::Completed(outcome) => {
                json!({"status":"completed","output":outcome.output}).to_string()
            }
            DispatchResult::Denied => json!({"status":"denied"}).to_string(),
            DispatchResult::ApprovalRequired => json!({"status":"approval_required"}).to_string(),
            DispatchResult::ToolNotFound => json!({"status":"tool_not_found"}).to_string(),
            DispatchResult::InvalidArguments => json!({"status":"invalid_arguments"}).to_string(),
        }
    }
    #[tool(description = "Return the OpenAgentOS MCP server version.")]
    fn openagent_version(&self) -> String {
        json!({"version": env!("CARGO_PKG_VERSION")}).to_string()
    }
    #[tool(
        description = "Return aggregate task counts by status from local history, without task contents."
    )]
    fn task_status_counts(&self) -> String {
        let result = history_path().and_then(|path| match std::fs::read(path) {
            Ok(bytes) => Ok(summarize(&bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(summarize(&[])),
            Err(error) => Err(error.to_string()),
        });
        match result {
            Ok(value) => value.to_string(),
            Err(error) => json!({"error": error}).to_string(),
        }
    }
}

#[prompt_router]
impl OpenAgentServer {
    #[prompt(
        name = "server_overview",
        description = "Start a concise inspection of the OpenAgentOS MCP server."
    )]
    async fn server_overview(&self) -> Vec<PromptMessage> {
        vec![PromptMessage::new_text(
            Role::User,
            "Use openagent_version to identify this server. Summarize the available MCP tools and report the version.",
        )]
    }

    #[prompt(
        name = "task_summary",
        description = "Summarize the aggregate task status counts."
    )]
    async fn task_summary(&self) -> Vec<PromptMessage> {
        vec![PromptMessage::new_text(
            Role::User,
            "Read task_status_counts and summarize the counts by status. State if the history is empty.",
        )]
    }
}

#[tool_handler(router = self.tool_router)]
#[prompt_handler(router = self.prompt_router)]
impl ServerHandler for OpenAgentServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_prompts().enable_resources().build())
            .with_instructions("OpenAgentOS provides version and aggregate task status tools, corresponding resources, and prompt templates.")
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, rmcp::ErrorData> {
        Ok(ListResourcesResult {
            resources: vec![
                Resource::new("openagent://server/info", "Server information"),
                Resource::new("openagent://tasks/summary", "Aggregate task status"),
            ],
            ..Default::default()
        })
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, rmcp::ErrorData> {
        let value = match request.uri.as_str() {
            "openagent://server/info" => self.openagent_version(),
            "openagent://tasks/summary" => self.task_status_counts(),
            _ => {
                return Err(rmcp::ErrorData::resource_not_found(
                    "Resource not found",
                    Some(json!({"uri": request.uri})),
                ));
            }
        };
        Ok(ReadResourceResult::new(vec![ResourceContents::text(value, request.uri)]).into())
    }
}

fn http_router() -> axum::Router {
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true);
    let service = StreamableHttpService::new(
        || Ok(OpenAgentServer::new()),
        LocalSessionManager::default().into(),
        config,
    );
    axum::Router::new().route_service("/mcp", service)
}

fn secured_http_router(
    security: std::sync::Arc<openagent_mcp::http_security::HttpSecurity>,
) -> axum::Router {
    use axum::{
        extract::State,
        http::{HeaderMap, StatusCode},
        middleware::{self, Next},
        response::Response,
    };
    async fn authorize_request(
        State(security): State<std::sync::Arc<openagent_mcp::http_security::HttpSecurity>>,
        headers: HeaderMap,
        request: axum::extract::Request,
        next: Next,
    ) -> Result<Response, StatusCode> {
        security.authorize(&headers)?;
        Ok(next.run(request).await)
    }
    http_router().layer(middleware::from_fn_with_state(security, authorize_request))
}
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--self-test-http") {
        if args.len() != 2 {
            return Err("Usage: openagent-mcp --self-test-http <port>".into());
        }
        let port: u16 = args[1].parse()?;
        let result = openagent_mcp::inspect_authenticated_local_http(port).await?;
        if !result.tools.iter().any(|name| name == "openagent_version") {
            return Err("MCP self-test failed: version tool not advertised".into());
        }
        openagent_mcp::verify_authenticated_local_http_call(port).await?;
        println!("AUTHENTICATED MCP SELF-TEST PASSED");
    } else if args.len() == 1 && args[0] == "--init-http-credential" {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| "Secure token generation failed")?;
        let mut token = String::with_capacity(64);
        for byte in bytes {
            use std::fmt::Write;
            write!(&mut token, "{byte:02x}")?;
        }
        bytes.fill(0);
        let result = openagent_mcp::credential_store::create_mcp_token(&token);
        if let Err(error) = result {
            token.clear();
            return Err(error.into());
        }
        let verified = openagent_mcp::credential_store::read_mcp_token()
            .map(|stored| stored == token)
            .unwrap_or(false);
        token.clear();
        if !verified {
            return Err("Credential verification failed".into());
        }
        println!("HTTP credential initialized and verified");
    } else if args.first().map(String::as_str) == Some("--http") {
        let token = openagent_mcp::credential_store::read_mcp_token()
            .map_err(|e| format!("HTTP credential unavailable: {e}"))?;
        let _security = openagent_mcp::http_security::HttpSecurity::new(token)
            .map_err(|e| format!("HTTP authentication configuration invalid: {e}"))?;
        let port: u16 = args.get(1).map(String::as_str).unwrap_or("3000").parse()?;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
        eprintln!("OpenAgentOS MCP: http://{}/mcp", listener.local_addr()?);
        axum::serve(
            listener,
            secured_http_router(std::sync::Arc::new(_security)),
        )
        .await?;
    } else if args.is_empty() {
        let service = OpenAgentServer::new().serve(stdio()).await?;
        service.waiting().await?;
    } else {
        return Err("Usage: openagent-mcp [--http [port]]".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use openagent_core::TaskStatus;
    use rmcp::ClientServiceExt;
    #[test]
    fn counts_latest_status_and_invalid_records() {
        let mut task = TaskRecord::new("private request");
        let mut data = serde_json::to_vec(&task).unwrap();
        data.push(b'\n');
        task.status = TaskStatus::Completed;
        data.extend(serde_json::to_vec(&task).unwrap());
        data.extend(b"\ninvalid\n");
        let summary = summarize(&data);
        assert_eq!(summary["task_count"], 1);
        assert_eq!(summary["by_status"]["completed"], 1);
        assert_eq!(summary["invalid_lines"], 1);
        assert!(!summary.to_string().contains("private request"));
    }
    #[tokio::test]
    async fn http_discovery_and_call() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/mcp", listener.local_addr().unwrap());
        let server =
            tokio::spawn(async move { axum::serve(listener, http_router()).await.unwrap() });
        let discovery = openagent_mcp::discover_http(&endpoint).await.unwrap();
        assert!(discovery.tools.iter().any(|n| n == "openagent_version"));
        let result = openagent_mcp::call_http(
            &endpoint,
            "openagent_version".into(),
            serde_json::Map::new(),
        )
        .await
        .unwrap();
        assert!(result.to_string().contains(env!("CARGO_PKG_VERSION")));
        let transport = rmcp::transport::StreamableHttpClientTransport::from_uri(endpoint.clone());
        let client = rmcp::model::ClientConfig::default()
            .serve_with_lifecycle(
                transport,
                rmcp::ClientLifecycleMode::Discover {
                    preferred_versions: vec![rmcp::model::ProtocolVersion::V_2026_07_28],
                },
            )
            .await
            .unwrap();
        let prompts = client.list_all_prompts().await.unwrap();
        assert!(prompts.iter().any(|p| p.name == "task_summary"));
        let resources = client.list_all_resources().await.unwrap();
        assert!(
            resources
                .iter()
                .any(|r| r.uri == "openagent://tasks/summary")
        );
        let result = client
            .read_resource(rmcp::model::ReadResourceRequestParams::new(
                "openagent://tasks/summary",
            ))
            .await
            .unwrap();
        assert!(!result.contents.is_empty());
        assert!(
            client
                .read_resource(rmcp::model::ReadResourceRequestParams::new(
                    "openagent://unknown"
                ))
                .await
                .is_err()
        );
        let _ = client.cancel().await;
        server.abort();
    }
}
