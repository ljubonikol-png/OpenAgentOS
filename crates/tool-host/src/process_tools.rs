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
            description:"List running Windows processes with Id, ProcessName and, when Windows allows it, the executable Path. Use it to find a PID for process_terminate or to check whether a program runs.".into(),
            input_schema:json!({"type":"object","properties":{"name_filter":{"type":"string","description":"Keep only names that contain this text, ignoring case, e.g. chrome (names have no .exe)"},"limit":{"type":"integer","minimum":1,"maximum":2000,"description":"Maximum number of processes to return, after name_filter; default 300"}},"additionalProperties":false}),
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
            let script =
                "$p=Get-Process | Select-Object Id,ProcessName,Path; $p | ConvertTo-Json -Compress";
            let mut cmd = crate::windows_tools::powershell(script);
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
                    rows.truncate(limit as usize);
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
            description:"Start a program without a shell and return its pid at once. It does not wait for the program and its output is discarded, so it suits GUI apps and detached programs. To get output use windows_powershell_execute; for a background command whose output you need later use windows_powershell_job.".into(),
            input_schema:json!({"type":"object","properties":{"program":{"type":"string","description":"Executable name on PATH or full path, e.g. notepad.exe"},"args":{"type":"array","items":{"type":"string"},"description":"Arguments, one per item; no shell quoting or variable expansion"},"working_directory":{"type":"string","description":"Existing directory to start in; defaults to the directory of this server"}},"required":["program"],"additionalProperties":false}),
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
            description:"Force-kill a Windows process and all its child processes by PID. Unsaved work in them is lost and this cannot be undone. Get the PID from process_list right before the call, because Windows reuses PIDs. To let an app close normally use windows_desktop with action window and operation close; for a job from windows_powershell_job use its stop action.".into(),
            input_schema:json!({"type":"object","properties":{"pid":{"type":"integer","minimum":1,"description":"Process ID from process_list or process_start"}},"required":["pid"],"additionalProperties":false}),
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
#[cfg(windows)]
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
