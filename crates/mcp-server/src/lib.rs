pub mod credential_store;
pub mod http_security;
pub mod tool_adapter;
use rmcp::{
    ClientLifecycleMode, ClientServiceExt,
    model::{CallToolRequestParams, ClientConfig, ProtocolVersion},
    transport::TokioChildProcess,
};
use serde::Serialize;
use std::path::Path;
use tokio::process::Command;

#[derive(Debug, Serialize)]
pub struct Inspection {
    pub protocol: String,
    pub tools: Vec<String>,
    pub version_result: serde_json::Value,
    pub status_result: serde_json::Value,
}

pub async fn inspect_stdio(executable: &Path) -> Result<Inspection, String> {
    let transport = TokioChildProcess::new(Command::new(executable)).map_err(|e| e.to_string())?;
    let client = ClientConfig::default()
        .serve_with_lifecycle(
            transport,
            ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    let tools = client
        .list_all_tools()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    let version = client
        .call_tool(CallToolRequestParams::new("openagent_version"))
        .await
        .map_err(|e| e.to_string())?;
    let status = client
        .call_tool(CallToolRequestParams::new("task_status_counts"))
        .await
        .map_err(|e| e.to_string())?;
    if version.is_error.unwrap_or(false) || status.is_error.unwrap_or(false) {
        return Err("MCP tool returned an error".into());
    }
    Ok(Inspection {
        protocol: "2026-07-28".into(),
        tools,
        version_result: serde_json::to_value(version).map_err(|e| e.to_string())?,
        status_result: serde_json::to_value(status).map_err(|e| e.to_string())?,
    })
}

#[derive(Debug, Serialize)]
pub struct HttpDiscovery {
    pub protocol: String,
    pub tools: Vec<String>,
    pub schemas: Vec<serde_json::Value>,
}

pub async fn discover_http(endpoint: &str) -> Result<HttpDiscovery, String> {
    use rmcp::transport::StreamableHttpClientTransport;
    let transport = StreamableHttpClientTransport::from_uri(endpoint.to_owned());
    let client = ClientConfig::default()
        .serve_with_lifecycle(
            transport,
            ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    let listed = client.list_all_tools().await.map_err(|e| e.to_string())?;
    let tools = listed.iter().map(|tool| tool.name.to_string()).collect();
    let schemas = listed
        .iter()
        .map(|tool| {
            serde_json::json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": tool.input_schema,
            })
        })
        .collect();
    let _ = client.cancel().await;
    Ok(HttpDiscovery {
        protocol: "2026-07-28".into(),
        tools,
        schemas,
    })
}

pub async fn call_http(
    endpoint: &str,
    name: String,
    arguments: serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, String> {
    use rmcp::transport::StreamableHttpClientTransport;
    let transport = StreamableHttpClientTransport::from_uri(endpoint.to_owned());
    let client = ClientConfig::default()
        .serve_with_lifecycle(
            transport,
            ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    let tools = client.list_all_tools().await.map_err(|e| e.to_string())?;
    if !tools.iter().any(|tool| tool.name == name) {
        let _ = client.cancel().await;
        return Err("Tool was not advertised by this server".into());
    }
    let result = client
        .call_tool(CallToolRequestParams::new(name).with_arguments(arguments))
        .await;
    let _ = client.cancel().await;
    serde_json::to_value(result.map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Discover tools from a user-selected stdio MCP server.
pub async fn discover_stdio(executable: &Path, args: &[String]) -> Result<HttpDiscovery, String> {
    let mut command = Command::new(executable);
    command.args(args);
    let transport = TokioChildProcess::new(command).map_err(|e| e.to_string())?;
    let client = ClientConfig::default()
        .serve_with_lifecycle(
            transport,
            ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    let result = client.list_all_tools().await.map_err(|e| e.to_string());
    let _ = client.cancel().await;
    let listed = result?;
    let tools = listed.iter().map(|tool| tool.name.to_string()).collect();
    let schemas = listed
        .iter()
        .map(|tool| {
            serde_json::json!({
                "name": tool.name, "description": tool.description, "inputSchema": tool.input_schema
            })
        })
        .collect();
    Ok(HttpDiscovery {
        protocol: "2026-07-28".into(),
        tools,
        schemas,
    })
}

/// Call an advertised tool on a user-selected stdio MCP server.
pub async fn call_stdio(
    executable: &Path,
    args: &[String],
    name: String,
    arguments: serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let mut command = Command::new(executable);
    command.args(args);
    let transport = TokioChildProcess::new(command).map_err(|e| e.to_string())?;
    let client = ClientConfig::default()
        .serve_with_lifecycle(
            transport,
            ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    let tools = client.list_all_tools().await.map_err(|e| e.to_string())?;
    if !tools.iter().any(|tool| tool.name == name) {
        let _ = client.cancel().await;
        return Err("Tool was not advertised by this server".into());
    }
    let result = client
        .call_tool(CallToolRequestParams::new(name).with_arguments(arguments))
        .await;
    let _ = client.cancel().await;
    serde_json::to_value(result.map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Connection used for a single MCP console operation.
pub enum ConsoleTransport<'a> {
    Http(&'a str),
    Stdio(&'a Path, &'a [String]),
}

#[derive(Debug, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConsoleOperation {
    List,
    ReadResource {
        uri: String,
    },
    GetPrompt {
        name: String,
        #[serde(default)]
        arguments: serde_json::Map<String, serde_json::Value>,
    },
}

/// Discover or read MCP resources and prompt templates using either transport.
pub async fn console_operation(
    transport: ConsoleTransport<'_>,
    operation: ConsoleOperation,
) -> Result<serde_json::Value, String> {
    use rmcp::model::{GetPromptRequestParams, ReadResourceRequestParams};
    use rmcp::transport::StreamableHttpClientTransport;
    let client = match transport {
        ConsoleTransport::Http(endpoint) => {
            ClientConfig::default()
                .serve_with_lifecycle(
                    StreamableHttpClientTransport::from_uri(endpoint.to_owned()),
                    ClientLifecycleMode::Discover {
                        preferred_versions: vec![ProtocolVersion::V_2026_07_28],
                    },
                )
                .await
        }
        ConsoleTransport::Stdio(executable, args) => {
            let mut command = Command::new(executable);
            command.args(args);
            let transport = TokioChildProcess::new(command).map_err(|e| e.to_string())?;
            ClientConfig::default()
                .serve_with_lifecycle(
                    transport,
                    ClientLifecycleMode::Discover {
                        preferred_versions: vec![ProtocolVersion::V_2026_07_28],
                    },
                )
                .await
        }
    }
    .map_err(|e| e.to_string())?;
    let result = async {
        match operation {
            ConsoleOperation::List => {
                let prompts = client.list_all_prompts().await.map_err(|e| e.to_string());
                let resources = client.list_all_resources().await.map_err(|e| e.to_string());
                Ok(serde_json::json!({
                    "prompts": prompts.as_ref().ok(),
                    "resources": resources.as_ref().ok(),
                    "prompt_error": prompts.err(),
                    "resource_error": resources.err()
                }))
            }
            ConsoleOperation::ReadResource { uri } => {
                let value = client
                    .read_resource(ReadResourceRequestParams::new(uri))
                    .await
                    .map_err(|e| e.to_string())?;
                serde_json::to_value(value).map_err(|e| e.to_string())
            }
            ConsoleOperation::GetPrompt { name, arguments } => {
                let params: GetPromptRequestParams =
                    serde_json::from_value(serde_json::json!({"name":name,"arguments":arguments}))
                        .map_err(|e| e.to_string())?;
                let value = client.get_prompt(params).await.map_err(|e| e.to_string())?;
                serde_json::to_value(value).map_err(|e| e.to_string())
            }
        }
    }
    .await;
    let _ = client.cancel().await;
    result
}

/// Inspect the local OpenAgentOS MCP server using its Windows Credential Manager token.
pub async fn inspect_authenticated_local_http(port: u16) -> Result<HttpDiscovery, String> {
    use rmcp::transport::StreamableHttpClientTransport;
    use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
    let token = crate::credential_store::read_mcp_token()?;
    let endpoint = format!("http://127.0.0.1:{port}/mcp");
    let mut config = StreamableHttpClientTransportConfig::default();
    config.uri = endpoint.into();
    config.auth_header = Some(token);
    let transport = StreamableHttpClientTransport::from_config(config);
    let client = ClientConfig::default()
        .serve_with_lifecycle(
            transport,
            ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    let result = client.list_all_tools().await.map_err(|e| e.to_string());
    let _ = client.cancel().await;
    let listed = result?;
    Ok(HttpDiscovery {
        protocol: "2026-07-28".into(),
        tools: listed.iter().map(|tool| tool.name.to_string()).collect(),
        schemas: listed
            .iter()
            .map(|tool| {
                serde_json::json!({
                    "name": tool.name,
                    "description": tool.description,
                    "inputSchema": tool.input_schema
                })
            })
            .collect(),
    })
}

pub async fn verify_authenticated_local_http_call(port: u16) -> Result<(), String> {
    use rmcp::transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    };
    let token = crate::credential_store::read_mcp_token()?;
    let mut config = StreamableHttpClientTransportConfig::default();
    config.uri = format!("http://127.0.0.1:{port}/mcp").into();
    config.auth_header = Some(token);
    let transport = StreamableHttpClientTransport::from_config(config);
    let client = ClientConfig::default()
        .serve_with_lifecycle(
            transport,
            ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    let result = client
        .call_tool(CallToolRequestParams::new("openagent_version"))
        .await;
    let _ = client.cancel().await;
    let result = result.map_err(|e| e.to_string())?;
    if result.is_error.unwrap_or(false) {
        return Err("Authenticated MCP tool returned an error".into());
    }
    if result.content.is_empty() {
        return Err("Authenticated MCP tool returned no content".into());
    }
    Ok(())
}

pub async fn call_authenticated_local_http(
    port: u16,
    name: String,
    arguments: serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, String> {
    use rmcp::transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    };
    let token = crate::credential_store::read_mcp_token()?;
    let mut config = StreamableHttpClientTransportConfig::default();
    config.uri = format!("http://127.0.0.1:{port}/mcp").into();
    config.auth_header = Some(token);
    let transport = StreamableHttpClientTransport::from_config(config);
    let client = ClientConfig::default()
        .serve_with_lifecycle(
            transport,
            ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    let listed = client.list_all_tools().await.map_err(|e| e.to_string())?;
    if !listed.iter().any(|tool| tool.name == name) {
        let _ = client.cancel().await;
        return Err("Tool is not advertised by the local server".into());
    }
    let result = client
        .call_tool(CallToolRequestParams::new(name).with_arguments(arguments))
        .await;
    let _ = client.cancel().await;
    serde_json::to_value(result.map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
