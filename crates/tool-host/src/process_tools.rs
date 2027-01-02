use async_trait::async_trait;
use openagent_tool_api::{
    ComputerTool, RiskClass, ToolContext, ToolDescriptor, ToolOutcome, ToolOutcomeKind,
};
use serde_json::{Value, json};
use std::time::SystemTime;

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
fn result(kind: ToolOutcomeKind, output: Value, error: Option<String>, start: u128) -> ToolOutcome {
    ToolOutcome {
        kind,
        output,
        error,
        started_unix_ms: start,
        finished_unix_ms: now_ms(),
    }
}

pub struct ProcessListTool;
#[async_trait]
impl ComputerTool for ProcessListTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name:"process.list".into(),
            description:"Enumerate running Windows processes, returning process ID, name, and executable path when available.".into(),
            input_schema:json!({"type":"object","properties":{"name_filter":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":2000}},"additionalProperties":false}),
            risk:RiskClass::ReadOnly, capabilities:vec!["process.enumeration".into()], timeout_ms:Some(30_000)
        }
    }
    async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
        let start = now_ms();
        #[cfg(windows)]
        {
            let filter = input
                .get("name_filter")
                .and_then(Value::as_str)
                .unwrap_or("");
            let limit = input
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(300)
                .clamp(1, 2000);
            let script = "$p=Get-Process | Select-Object -First $env:OA_LIMIT Id,ProcessName,Path; $p | ConvertTo-Json -Compress";
            let mut cmd = crate::windows_tools::powershell(script);
            cmd.env("OA_LIMIT", limit.to_string());
            match crate::exec::run(&mut cmd, std::time::Duration::from_secs(30)).await {
                Ok(out) if out.status.is_some_and(|s| s.success()) => {
                    let parsed: Value =
                        serde_json::from_str(&out.stdout).unwrap_or_else(|_| json!([]));
                    let mut rows = parsed.as_array().cloned().unwrap_or_else(|| {
                        if parsed.is_null() {
                            vec![]
                        } else {
                            vec![parsed]
                        }
                    });
                    if !filter.is_empty() {
                        rows.retain(|p| {
                            p.get("ProcessName")
                                .and_then(Value::as_str)
                                .is_some_and(|n| n.to_lowercase().contains(&filter.to_lowercase()))
                        });
                    }
                    result(
                        ToolOutcomeKind::Succeeded,
                        json!({"processes":rows,"count":rows.len()}),
                        None,
                        start,
                    )
                }
                Ok(out) => result(
                    ToolOutcomeKind::Failed,
                    json!({"stderr":out.stderr}),
                    Some("Get-Process failed".into()),
                    start,
                ),
                Err(e) => result(
                    ToolOutcomeKind::Failed,
                    json!({}),
                    Some(e.to_string()),
                    start,
                ),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = input;
            result(
                ToolOutcomeKind::Unavailable,
                json!({}),
                Some("Windows only".into()),
                start,
            )
        }
    }
}

pub struct ProcessStartTool;
#[async_trait]
impl ComputerTool for ProcessStartTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name:"process.start".into(),
            description:"Start an executable directly without invoking a shell. Arguments are passed as separate argv values.".into(),
            input_schema:json!({"type":"object","properties":{"program":{"type":"string"},"args":{"type":"array","items":{"type":"string"}},"working_directory":{"type":"string"}},"required":["program"],"additionalProperties":false}),
            risk:RiskClass::Privileged,capabilities:vec!["process.start".into()],timeout_ms:Some(30_000)
        }
    }
    async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
        let start = now_ms();
        let Some(program) = input.get("program").and_then(Value::as_str) else {
            return result(
                ToolOutcomeKind::InvalidInput,
                json!({}),
                Some("program is required".into()),
                start,
            );
        };
        let args: Vec<String> = input
            .get("args")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let cwd = input.get("working_directory").and_then(Value::as_str);
        if let Some(dir) = cwd {
            if !std::path::Path::new(dir).is_dir() {
                return result(
                    ToolOutcomeKind::InvalidInput,
                    json!({}),
                    Some("working_directory does not exist".into()),
                    start,
                );
            }
        }
        match tokio::process::Command::new(program)
            .args(&args)
            .current_dir(cwd.unwrap_or("."))
            // stdout servera je JSON-RPC tok; program ne sme da pise u njega.
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(child) => result(
                ToolOutcomeKind::Succeeded,
                json!({"program":program,"args":args,"pid":child.id()}),
                None,
                start,
            ),
            Err(e) => result(
                ToolOutcomeKind::Failed,
                json!({"program":program}),
                Some(e.to_string()),
                start,
            ),
        }
    }
}

pub struct ProcessTerminateTool;
#[async_trait]
impl ComputerTool for ProcessTerminateTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name:"process.terminate".into(),
            description:"Terminate a Windows process tree by PID. This is a destructive process action and requires user policy approval.".into(),
            input_schema:json!({"type":"object","properties":{"pid":{"type":"integer","minimum":1}},"required":["pid"],"additionalProperties":false}),
            risk:RiskClass::Destructive,capabilities:vec!["process.terminate".into()],timeout_ms:Some(30_000)
        }
    }
    async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
        let start = now_ms();
        let Some(pid) = input
            .get("pid")
            .and_then(Value::as_u64)
            .filter(|p| *p > 0 && *p <= u32::MAX as u64)
        else {
            return result(
                ToolOutcomeKind::InvalidInput,
                json!({}),
                Some("Valid pid is required".into()),
                start,
            );
        };
        #[cfg(windows)]
        {
            use tokio::process::Command;
            match Command::new("taskkill.exe")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdin(std::process::Stdio::null())
                .output()
                .await
            {
                Ok(out) if out.status.success() => result(
                    ToolOutcomeKind::Succeeded,
                    json!({"pid":pid,"stdout":String::from_utf8_lossy(&out.stdout)}),
                    None,
                    start,
                ),
                Ok(out) => result(
                    ToolOutcomeKind::Failed,
                    json!({"pid":pid,"stdout":String::from_utf8_lossy(&out.stdout),"stderr":String::from_utf8_lossy(&out.stderr)}),
                    Some("taskkill failed".into()),
                    start,
                ),
                Err(e) => result(
                    ToolOutcomeKind::Failed,
                    json!({"pid":pid}),
                    Some(e.to_string()),
                    start,
                ),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = pid;
            result(
                ToolOutcomeKind::Unavailable,
                json!({}),
                Some("Windows only".into()),
                start,
            )
        }
    }
}

pub fn register_process_tools(
    registry: &mut crate::ToolRegistry,
) -> Result<(), crate::RegistryError> {
    registry.register(std::sync::Arc::new(ProcessListTool))?;
    registry.register(std::sync::Arc::new(ProcessStartTool))?;
    registry.register(std::sync::Arc::new(ProcessTerminateTool))?;
    Ok(())
}

#[cfg(test)]
mod process_tests {
    use super::*;
    #[test]
    fn process_tool_risk_and_schemas_are_explicit() {
        assert_eq!(ProcessListTool.descriptor().risk, RiskClass::ReadOnly);
        assert_eq!(ProcessStartTool.descriptor().risk, RiskClass::Privileged);
        assert_eq!(
            ProcessTerminateTool.descriptor().risk,
            RiskClass::Destructive
        );
        assert_eq!(
            ProcessTerminateTool.descriptor().input_schema["required"][0],
            "pid"
        );
    }
}
#[tokio::test]
async fn process_list_reads_live_windows_process_table() {
    let tool = ProcessListTool;
    let output = tool
        .execute(
            json!({"limit":10}),
            ToolContext {
                task_id: "process-list-test".into(),
                cancellation_requested: false,
                timeout: Some(std::time::Duration::from_secs(10)),
            },
        )
        .await;
    assert!(
        matches!(output.kind, ToolOutcomeKind::Succeeded),
        "process listing failed: {:?}",
        output
    );
    assert!(
        output.output["count"].as_u64().unwrap_or(0) > 0,
        "no process rows returned: {:?}",
        output
    );
}
