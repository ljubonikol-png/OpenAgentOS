use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use openagent_tool_api::{
    ComputerTool, RiskClass, ToolContext, ToolDescriptor, ToolOutcome, ToolOutcomeKind,
};
use serde_json::{Value, json};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SCRIPT: &str = include_str!("desktop_ui.ps1");

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn encoded_script() -> String {
    let bytes: Vec<u8> = SCRIPT.encode_utf16().flat_map(u16::to_le_bytes).collect();
    STANDARD.encode(bytes)
}

async fn execute_ui(input: Value, context: ToolContext) -> ToolOutcome {
    let started = now_ms();
    let outcome = |kind, output, error| ToolOutcome {
        kind,
        output,
        error,
        started_unix_ms: started,
        finished_unix_ms: now_ms(),
    };
    let mut command = tokio::process::Command::new("powershell.exe");
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-EncodedCommand",
            &encoded_script(),
        ])
        .env("DESKRUKA_UI_INPUT", input.to_string());
    let timeout = context.timeout.unwrap_or(Duration::from_secs(60));
    match crate::exec::run(&mut command, timeout).await {
        Err(error) => outcome(
            ToolOutcomeKind::Failed,
            Value::Null,
            Some(error.to_string()),
        ),
        Ok(crate::exec::Output { status: None, .. }) => outcome(
            ToolOutcomeKind::TimedOut,
            Value::Null,
            Some("Desktop action timed out".into()),
        ),
        Ok(output) => {
            let parsed = serde_json::from_str::<Value>(&output.stdout);
            match (output.status.is_some_and(|s| s.success()), parsed) {
                (true, Ok(value)) => outcome(ToolOutcomeKind::Succeeded, value, None),
                (_, value) => {
                    let detail = value
                        .ok()
                        .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
                        .unwrap_or_else(|| output.stderr.trim().to_string());
                    outcome(ToolOutcomeKind::Failed, Value::Null, Some(detail))
                }
            }
        }
    }
}

pub struct DesktopUiTool;

#[async_trait]
impl ComputerTool for DesktopUiTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "windows.desktop".into(),
            description: "See and control the Windows desktop through UI Automation, mouse, keyboard, clipboard and screenshots. Usual order: windows lists open windows with their hwnd, tree lists the elements of one window with their index, element acts on one of them. Prefer element over mouse and keys, which act on whatever is on top or focused and take over the real cursor. screenshot returns an image of all monitors and saves a PNG under .deskruka in the user profile. Needs a signed-in, unlocked desktop session. Element indices are from the latest tree and may change. mouse operation: move, left, right, middle, double, down, up (drag = down then up), scroll (value = delta, 120 per notch). keys uses .NET SendKeys syntax (^s, %{F4}, {ENTER}). element operation: focus, invoke, set_value. window operation: focus, close, minimize, maximize, restore.".into(),
            input_schema: json!({"type":"object","properties":{
                "action":{"type":"string","enum":["windows","tree","element","window","mouse","keys","clipboard_read","clipboard_write","screenshot"],"description":"tree and window need hwnd; element needs hwnd, index and operation; mouse needs x, y and operation; keys needs keys; clipboard_write needs text"},
                "hwnd":{"type":"integer","description":"Window handle returned by windows"},
                "index":{"type":"integer","description":"Element index returned by tree, for element"},
                "offset":{"type":"integer","description":"First element to return, for tree; default 0"},
                "limit":{"type":"integer","description":"Number of elements to return, for tree; default 100"},
                "operation":{"type":"string","description":"What to do, for element, window and mouse; allowed values are in the tool description"},
                "value":{"type":"string","description":"New text for set_value, or wheel delta for scroll"},
                "x":{"type":"integer","description":"Screen x in physical pixels, for mouse"},
                "y":{"type":"integer","description":"Screen y in physical pixels, for mouse"},
                "keys":{"type":"string","description":"SendKeys string sent to the focused window"},
                "text":{"type":"string","description":"Text for clipboard_write"}
            },"required":["action"]}),
            risk: RiskClass::Privileged, capabilities: vec!["windows_ui".into()], timeout_ms: Some(60_000),
        }
    }
    async fn execute(&self, input: Value, context: ToolContext) -> ToolOutcome {
        execute_ui(input, context).await
    }
}

pub struct ChromeTool;

#[async_trait]
impl ComputerTool for ChromeTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "chrome.open".into(),
            description: "Open Google Chrome on the Windows desktop, optionally at an HTTP or HTTPS URL, and return at once without waiting for the page. It does not return page content; use windows_desktop to read or control the window. Fails if Chrome is not installed.".into(),
            input_schema: json!({"type":"object","properties":{"url":{"type":"string","description":"HTTP or HTTPS address; leave out to just open Chrome"}}}),
            risk: RiskClass::Privileged, capabilities: vec!["chrome".into()], timeout_ms: Some(60_000),
        }
    }
    async fn execute(&self, input: Value, context: ToolContext) -> ToolOutcome {
        execute_ui(
            json!({"action":"chrome_open","url":input.get("url")}),
            context,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[tokio::test]
    async fn enumerates_live_windows() {
        let result = execute_ui(
            json!({"action": "windows"}),
            ToolContext {
                task_id: "test".into(),
                cancellation_requested: false,
                timeout: Some(Duration::from_secs(30)),
            },
        )
        .await;
        assert!(
            matches!(result.kind, ToolOutcomeKind::Succeeded),
            "{:?}",
            result.error
        );
        assert!(result.output["windows"].is_array());
    }

    #[test]
    fn powershell_script_is_encoded() {
        assert!(!encoded_script().is_empty());
        assert!(matches!(
            DesktopUiTool.descriptor().risk,
            RiskClass::Privileged
        ));
        assert_eq!(ChromeTool.descriptor().name, "chrome.open");
    }
}

#[cfg(test)]
mod interactive_chrome_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[tokio::test]
    #[ignore = "Opens a local test page in Chrome"]
    async fn chrome_opens_and_exposes_local_page_to_ui_automation() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0; 4096];
                let _ = stream.read(&mut buf);
                let body = "<html><head><title>OpenAgentOS Local UI Test</title></head><body><button>Local test button</button></body></html>";
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        let context = || ToolContext {
            task_id: "interactive-test".into(),
            cancellation_requested: false,
            timeout: Some(Duration::from_secs(30)),
        };
        let launch = ChromeTool
            .execute(json!({"url": format!("http://{address}/")}), context())
            .await;
        assert!(
            matches!(launch.kind, ToolOutcomeKind::Succeeded),
            "{:?}",
            launch.error
        );
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let windows = execute_ui(json!({"action":"windows"}), context()).await;
            if let Some(window) = windows.output["windows"].as_array().and_then(|ws| {
                ws.iter().find(|w| {
                    w["title"]
                        .as_str()
                        .is_some_and(|t| t.contains("OpenAgentOS Local UI Test"))
                })
            }) {
                let tree = execute_ui(
                    json!({"action":"tree", "hwnd":window["hwnd"], "limit":500}),
                    context(),
                )
                .await;
                assert!(
                    matches!(tree.kind, ToolOutcomeKind::Succeeded),
                    "{:?}",
                    tree.error
                );
                assert!(
                    tree.output["elements"]
                        .as_array()
                        .is_some_and(|es| es.iter().any(|e| e["name"]
                            .as_str()
                            .is_some_and(|n| n.contains("Local test button"))))
                );
                return;
            }
        }
        panic!("Chrome test window was not found");
    }
}
