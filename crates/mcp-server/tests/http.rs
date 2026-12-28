use rmcp::{
    tool, tool_router,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};

#[derive(Clone)]
struct TestServer;

#[tool_router(server_handler)]
impl TestServer {
    #[tool(description = "Return the test server name.")]
    fn name(&self) -> String {
        "local-test".into()
    }
}

#[tokio::test]
async fn discovers_tools_over_streamable_http() {
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true);
    let service = StreamableHttpService::new(
        || Ok(TestServer),
        LocalSessionManager::default().into(),
        config,
    );
    let app = axum::Router::new().route_service("/mcp", service);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let endpoint = format!("http://{address}/mcp");
    let result = openagent_mcp::discover_http(&endpoint).await.unwrap();
    assert_eq!(result.protocol, "2026-07-28");
    assert!(result.tools.iter().any(|name| name == "name"));
    let result = openagent_mcp::call_http(&endpoint, "name".into(), serde_json::Map::new())
        .await
        .unwrap();
    assert!(result.to_string().contains("local-test"));
    server.abort();
}
