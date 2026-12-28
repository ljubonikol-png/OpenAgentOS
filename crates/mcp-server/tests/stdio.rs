use rmcp::{
    ClientLifecycleMode, ClientServiceExt,
    model::{
        CallToolRequestParams, ClientConfig, GetPromptRequestParams, ProtocolVersion,
        ReadResourceRequestParams,
    },
    transport::TokioChildProcess,
};
use tokio::process::Command;

#[tokio::test]
async fn discovers_and_calls_local_server() {
    let transport =
        TokioChildProcess::new(Command::new(env!("CARGO_BIN_EXE_openagent-mcp"))).unwrap();
    let client = ClientConfig::default()
        .serve_with_lifecycle(
            transport,
            ClientLifecycleMode::Discover {
                preferred_versions: vec![ProtocolVersion::V_2026_07_28],
            },
        )
        .await
        .unwrap();
    let tools = client.list_all_tools().await.unwrap();
    assert!(tools.iter().any(|tool| tool.name == "openagent_version"));
    assert!(tools.iter().any(|tool| tool.name == "task_status_counts"));
    let prompts = client.list_all_prompts().await.unwrap();
    assert!(prompts.iter().any(|p| p.name == "server_overview"));
    assert!(prompts.iter().any(|p| p.name == "task_summary"));
    let prompt = client
        .get_prompt(GetPromptRequestParams::new("server_overview"))
        .await
        .unwrap();
    assert!(!prompt.messages.is_empty());
    let resources = client.list_all_resources().await.unwrap();
    assert!(resources.iter().any(|r| r.uri == "openagent://server/info"));
    let resource = client
        .read_resource(ReadResourceRequestParams::new("openagent://server/info"))
        .await
        .unwrap();
    assert!(!resource.contents.is_empty());
    let result = client
        .call_tool(CallToolRequestParams::new("openagent_version"))
        .await
        .unwrap();
    assert!(!result.is_error.unwrap_or(false));
}

#[tokio::test]
async fn generic_stdio_discovery_and_call() {
    let executable = std::path::Path::new(env!("CARGO_BIN_EXE_openagent-mcp"));
    let discovery = openagent_mcp::discover_stdio(executable, &[])
        .await
        .unwrap();
    assert!(discovery.tools.iter().any(|n| n == "openagent_version"));
    let result = openagent_mcp::call_stdio(
        executable,
        &[],
        "openagent_version".into(),
        serde_json::Map::new(),
    )
    .await
    .unwrap();
    assert!(result.to_string().contains("0.1.0"));
}

#[tokio::test]
async fn console_operations_work_over_stdio() {
    use openagent_mcp::{ConsoleOperation, ConsoleTransport, console_operation};
    let executable = std::path::Path::new(env!("CARGO_BIN_EXE_openagent-mcp"));
    let listing = console_operation(
        ConsoleTransport::Stdio(executable, &[]),
        ConsoleOperation::List,
    )
    .await
    .unwrap();
    assert!(
        listing["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "server_overview")
    );
    assert!(
        listing["resources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["uri"] == "openagent://server/info")
    );
    let prompt = console_operation(
        ConsoleTransport::Stdio(executable, &[]),
        ConsoleOperation::GetPrompt {
            name: "server_overview".into(),
            arguments: serde_json::Map::new(),
        },
    )
    .await
    .unwrap();
    assert!(!prompt["messages"].as_array().unwrap().is_empty());
    let resource = console_operation(
        ConsoleTransport::Stdio(executable, &[]),
        ConsoleOperation::ReadResource {
            uri: "openagent://server/info".into(),
        },
    )
    .await
    .unwrap();
    assert!(!resource["contents"].as_array().unwrap().is_empty());
}
