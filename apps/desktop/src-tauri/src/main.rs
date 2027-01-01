#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod console_store;
mod instance;
mod mcp_profiles;
use console_store::Target;
use serde_json::{Map, Value};
use std::{path::Path, time::Duration};

#[tauri::command]
async fn discover(target: Target) -> Result<openagent_mcp::HttpDiscovery, String> {
    tokio::time::timeout(Duration::from_secs(30), async {
        match target {
            Target::LocalAuthenticated { port } => {
                openagent_mcp::inspect_authenticated_local_http(port).await
            }
            Target::Http { endpoint } => openagent_mcp::discover_http(&endpoint).await,
            Target::Stdio { executable, args } => {
                openagent_mcp::discover_stdio(Path::new(&executable), &args).await
            }
        }
    })
    .await
    .map_err(|_| "Discovery timed out".to_string())?
}
#[tauri::command]
async fn console_extra(
    target: Target,
    operation: openagent_mcp::ConsoleOperation,
) -> Result<Value, String> {
    use openagent_mcp::ConsoleTransport;
    tokio::time::timeout(Duration::from_secs(60), async {
        match target {
            Target::LocalAuthenticated { .. } => {
                Err("Local authenticated MCP operation is not yet connected".into())
            }
            Target::Http { endpoint } => {
                openagent_mcp::console_operation(ConsoleTransport::Http(&endpoint), operation).await
            }
            Target::Stdio { executable, args } => {
                openagent_mcp::console_operation(
                    ConsoleTransport::Stdio(Path::new(&executable), &args),
                    operation,
                )
                .await
            }
        }
    })
    .await
    .map_err(|_| "MCP operation timed out".to_string())?
}

#[derive(serde::Serialize)]
struct CallReply {
    result: Value,
    history_error: Option<String>,
}
#[tauri::command]
async fn call(
    target: Target,
    name: String,
    arguments: Map<String, Value>,
    save_result: bool,
) -> Result<CallReply, String> {
    let result = tokio::time::timeout(Duration::from_secs(60), async {
        match target {
            Target::LocalAuthenticated { port } => {
                openagent_mcp::call_authenticated_local_http(port, name.clone(), arguments).await
            }
            Target::Http { endpoint } => {
                openagent_mcp::call_http(&endpoint, name.clone(), arguments).await
            }
            Target::Stdio { executable, args } => {
                openagent_mcp::call_stdio(Path::new(&executable), &args, name.clone(), arguments)
                    .await
            }
        }
    })
    .await
    .map_err(|_| "Call timed out; outcome is unknown".to_string())??;
    let history_error = if save_result {
        console_store::save_result(name, result.clone()).err()
    } else {
        None
    };
    Ok(CallReply {
        result,
        history_error,
    })
}
fn main() {
    let _instance = match instance::acquire() {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("Cannot start: {error}");
            return;
        }
    };
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            discover,
            console_extra,
            call,
            console_store::profiles,
            console_store::save_profile,
            console_store::history,
            console_store::bundled_target
        ])
        .run(tauri::generate_context!())
        .expect("OpenAgent OS failed to start");
}
