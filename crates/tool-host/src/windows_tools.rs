use async_trait::async_trait;
use openagent_tool_api::{
    ComputerTool, RiskClass, ToolContext, ToolDescriptor, ToolOutcome, ToolOutcomeKind,
};
use serde_json::{Value, json};
use std::{path::PathBuf, time::Duration};

fn outcome(
    kind: ToolOutcomeKind,
    output: Value,
    error: Option<String>,
    started: u128,
) -> ToolOutcome {
    ToolOutcome {
        kind,
        output,
        error,
        started_unix_ms: started,
        finished_unix_ms: openagent_coreless_now_ms(),
    }
}
fn openagent_coreless_now_ms() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

/// PowerShell 5.1 pise u OEM kodnoj strani, pa bi se nasa slova izgubila bez UTF-8 podesavanja.
#[cfg(windows)]
pub(crate) fn powershell(source: &str) -> tokio::process::Command {
    let start = source.trim_start().to_lowercase();
    // Ove naredbe moraju biti prve u skripti, pa se ispred njih nista ne dodaje.
    let must_be_first = ["using ", "param", "#requires", "[cmdletbinding"]
        .iter()
        .any(|word| start.starts_with(word));
    let prefix = if must_be_first {
        ""
    } else {
        "[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); "
    };
    let mut command = tokio::process::Command::new("powershell.exe");
    command.args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        &format!("{prefix}{source}"),
    ]);
    command
}

pub struct PowerShellTool;
#[async_trait]
impl ComputerTool for PowerShellTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "windows.powershell.execute".into(),
            description: "Execute a PowerShell command on the user's Windows computer and return stdout, stderr, and exit code. The command runs with the current user's Windows permissions.".into(),
            input_schema: json!({
                "type":"object",
                "properties":{
                    "command":{"type":"string","description":"PowerShell source code to execute"},
                    "working_directory":{"type":"string","description":"Optional existing working directory"},
                    "timeout_ms":{"type":"integer","minimum":100,"maximum":86400000}
                },
                "required":["command"],
                "additionalProperties":false
            }),
            risk: RiskClass::Privileged,
            capabilities: vec!["windows".into(),"shell".into(),"process_execution".into()],
            timeout_ms: Some(120_000),
        }
    }

    async fn execute(&self, input: Value, context: ToolContext) -> ToolOutcome {
        let started = openagent_coreless_now_ms();
        let Some(command) = input.get("command").and_then(Value::as_str) else {
            return outcome(
                ToolOutcomeKind::InvalidInput,
                json!({}),
                Some("Required string field 'command' is missing".into()),
                started,
            );
        };
        let cwd = input
            .get("working_directory")
            .and_then(Value::as_str)
            .map(PathBuf::from);
        if let Some(ref dir) = cwd {
            if !dir.is_dir() {
                return outcome(
                    ToolOutcomeKind::InvalidInput,
                    json!({"working_directory":dir}),
                    Some("Working directory does not exist or is not a directory".into()),
                    started,
                );
            }
        }
        let requested_timeout = input
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .map(Duration::from_millis);
        let timeout = requested_timeout
            .or(context.timeout)
            .unwrap_or(Duration::from_secs(120));
        #[cfg(windows)]
        {
            let mut cmd = powershell(command);
            if let Some(dir) = cwd {
                cmd.current_dir(dir);
            }
            match crate::exec::run(&mut cmd, timeout).await {
                Ok(crate::exec::Output {
                    status: Some(status),
                    stdout,
                    stderr,
                }) => {
                    let code = status.code().unwrap_or(-1);
                    let (kind, error) = if status.success() {
                        (ToolOutcomeKind::Succeeded, None)
                    } else {
                        (
                            ToolOutcomeKind::Failed,
                            Some(format!("PowerShell exited with code {code}")),
                        )
                    };
                    outcome(
                        kind,
                        json!({"stdout":stdout,"stderr":stderr,"exit_code":code,"success":status.success()}),
                        error,
                        started,
                    )
                }
                Ok(partial) => outcome(
                    ToolOutcomeKind::TimedOut,
                    json!({"timeout_ms":timeout.as_millis(),"stdout":partial.stdout,"stderr":partial.stderr}),
                    Some("PowerShell execution timed out; the process tree was terminated and the output so far is included".into()),
                    started,
                ),
                Err(error) => outcome(
                    ToolOutcomeKind::Failed,
                    json!({}),
                    Some(format!("Failed to launch PowerShell: {error}")),
                    started,
                ),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (command, cwd, timeout);
            outcome(
                ToolOutcomeKind::Unavailable,
                json!({}),
                Some("This tool is only available on Windows".into()),
                started,
            )
        }
    }
}

pub struct FileReadTool;
#[async_trait]
impl ComputerTool for FileReadTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name:"filesystem.read_file".into(),
            description:"Read a UTF-8 text file from the local computer. For large files use offset (first line, from 1) and limit (number of lines). Binary files should use a dedicated inspection tool.".into(),
            input_schema:json!({"type":"object","properties":{"path":{"type":"string"},"offset":{"type":"integer","minimum":1},"limit":{"type":"integer","minimum":1}},"required":["path"],"additionalProperties":false}),
            risk:RiskClass::ReadOnly, capabilities:vec!["filesystem.read".into()], timeout_ms:Some(30_000)
        }
    }
    async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
        let started = openagent_coreless_now_ms();
        let Some(path) = input.get("path").and_then(Value::as_str) else {
            return outcome(
                ToolOutcomeKind::InvalidInput,
                json!({}),
                Some("Required string field 'path' is missing".into()),
                started,
            );
        };
        match tokio::fs::read_to_string(path).await {
            Ok(content) => {
                let (offset, limit) = (input["offset"].as_u64(), input["limit"].as_u64());
                let mut output = json!({"path":path,"bytes":content.len()});
                if offset.is_some() || limit.is_some() {
                    output["total_lines"] = json!(content.lines().count());
                    output["content"] = content
                        .split_inclusive('\n')
                        .skip(offset.unwrap_or(1).saturating_sub(1) as usize)
                        .take(limit.unwrap_or(u64::MAX) as usize)
                        .collect::<String>()
                        .into();
                } else {
                    output["content"] = content.into();
                }
                outcome(ToolOutcomeKind::Succeeded, output, None, started)
            }
            Err(error) => outcome(
                ToolOutcomeKind::Failed,
                json!({"path":path}),
                Some(error.to_string()),
                started,
            ),
        }
    }
}

pub struct FileListTool;
#[async_trait]
impl ComputerTool for FileListTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "filesystem.list_directory".into(),
            description:
                "List files and directories at a local path, including names, types, and sizes."
                    .into(),
            input_schema: json!({"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false}),
            risk: RiskClass::ReadOnly,
            capabilities: vec!["filesystem.read".into()],
            timeout_ms: Some(30_000),
        }
    }
    async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
        let started = openagent_coreless_now_ms();
        let Some(path) = input.get("path").and_then(Value::as_str) else {
            return outcome(
                ToolOutcomeKind::InvalidInput,
                json!({}),
                Some("Required string field 'path' is missing".into()),
                started,
            );
        };
        let mut entries = Vec::new();
        let mut dir = match tokio::fs::read_dir(path).await {
            Ok(v) => v,
            Err(e) => {
                return outcome(
                    ToolOutcomeKind::Failed,
                    json!({"path":path}),
                    Some(e.to_string()),
                    started,
                );
            }
        };
        loop {
            match dir.next_entry().await {
                Ok(Some(entry)) => {
                    let meta = entry.metadata().await.ok();
                    entries.push(json!({"name":entry.file_name().to_string_lossy(),"path":entry.path(),"is_directory":meta.as_ref().is_some_and(|m|m.is_dir()),"size":meta.map(|m|m.len())}));
                }
                Ok(None) => break,
                Err(e) => {
                    return outcome(
                        ToolOutcomeKind::Partial,
                        json!({"path":path,"entries":entries}),
                        Some(e.to_string()),
                        started,
                    );
                }
            }
        }
        outcome(
            ToolOutcomeKind::Succeeded,
            json!({"path":path,"entries":entries,"count":entries.len()}),
            None,
            started,
        )
    }
}

pub struct FileWriteTool;
#[async_trait]
impl ComputerTool for FileWriteTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name:"filesystem.write_file".into(),
            description:"Create or overwrite a UTF-8 text file at the requested path. Parent directories must already exist.".into(),
            input_schema:json!({"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"],"additionalProperties":false}),
            risk:RiskClass::ReversibleWrite,capabilities:vec!["filesystem.write".into()],timeout_ms:Some(30_000)
        }
    }
    async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
        let started = openagent_coreless_now_ms();
        let (Some(path), Some(content)) = (
            input.get("path").and_then(Value::as_str),
            input.get("content").and_then(Value::as_str),
        ) else {
            return outcome(
                ToolOutcomeKind::InvalidInput,
                json!({}),
                Some("Required string fields 'path' and 'content' are missing".into()),
                started,
            );
        };
        match tokio::fs::write(path, content).await {
            Ok(()) => outcome(
                ToolOutcomeKind::Succeeded,
                json!({"path":path,"bytes":content.len()}),
                None,
                started,
            ),
            Err(error) => outcome(
                ToolOutcomeKind::Failed,
                json!({"path":path}),
                Some(error.to_string()),
                started,
            ),
        }
    }
}

pub fn register_windows_core_tools(
    registry: &mut crate::ToolRegistry,
) -> Result<(), crate::RegistryError> {
    registry.register(std::sync::Arc::new(PowerShellTool))?;
    registry.register(std::sync::Arc::new(FileReadTool))?;
    registry.register(std::sync::Arc::new(FileListTool))?;
    registry.register(std::sync::Arc::new(FileWriteTool))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn core_tool_schemas_are_objects_and_named() {
        let tools: Vec<Box<dyn ComputerTool>> = vec![
            Box::new(PowerShellTool),
            Box::new(FileReadTool),
            Box::new(FileListTool),
            Box::new(FileWriteTool),
        ];
        let names: Vec<String> = tools.iter().map(|t| t.descriptor().name).collect();
        assert_eq!(
            names,
            vec![
                "windows.powershell.execute",
                "filesystem.read_file",
                "filesystem.list_directory",
                "filesystem.write_file"
            ]
        );
        assert!(
            tools
                .iter()
                .all(|t| t.descriptor().input_schema["type"] == "object")
        );
    }
}

#[tokio::test]
async fn powershell_executes_and_returns_stdout_on_windows() {
    let tool = PowerShellTool;
    let result = tool
        .execute(
            json!({"command":"Write-Output 'OPENAGENT_EXECUTION_TEST_OK'","timeout_ms":5000}),
            ToolContext {
                task_id: "integration-test".into(),
                cancellation_requested: false,
                timeout: Some(Duration::from_secs(5)),
            },
        )
        .await;
    assert!(
        matches!(result.kind, ToolOutcomeKind::Succeeded),
        "outcome: {:?}",
        result
    );
    assert!(
        result.output["stdout"]
            .as_str()
            .unwrap_or_default()
            .contains("OPENAGENT_EXECUTION_TEST_OK")
    );
}
