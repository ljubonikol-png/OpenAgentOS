//! Pozadinski PowerShell poslovi: dev serveri, buildovi i sve sto traje duze od jednog poziva.
use crate::{
    exec::{self, Running},
    windows_tools::powershell,
};
use async_trait::async_trait;
use openagent_tool_api::{
    ComputerTool, RiskClass, ToolContext, ToolDescriptor, ToolOutcome, ToolOutcomeKind,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex;

const CAP: usize = 1024 * 1024;

struct Job {
    command: String,
    running: Running,
}

#[derive(Default)]
struct Jobs {
    next: u64,
    map: BTreeMap<u64, Job>,
}

impl Drop for Jobs {
    fn drop(&mut self) {
        // Kraj servera: kill_on_drop gasi samo PowerShell, a ovde gasimo celo stablo.
        for job in self.map.values() {
            if let Some(pid) = job.running.child.id() {
                let _ = std::process::Command::new("taskkill.exe")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .stdin(std::process::Stdio::null())
                    .output();
            }
        }
    }
}

#[derive(Default)]
pub struct PowerShellJobTool(Mutex<Jobs>);

impl PowerShellJobTool {
    async fn handle(&self, input: &Value) -> Result<Value, String> {
        let id = || input["job_id"].as_u64().ok_or("job_id is required");
        match input["action"].as_str().unwrap_or_default() {
            "start" => {
                let text = input["command"].as_str().ok_or("command is required")?;
                let mut command = powershell(text);
                if let Some(dir) = input["working_directory"].as_str() {
                    if !std::path::Path::new(dir).is_dir() {
                        return Err("working_directory does not exist".into());
                    }
                    command.current_dir(dir);
                }
                let running = exec::spawn(&mut command, CAP).map_err(|e| e.to_string())?;
                let pid = running.child.id();
                let mut jobs = self.0.lock().await;
                jobs.next += 1;
                let id = jobs.next;
                let command = text.to_owned();
                jobs.map.insert(id, Job { command, running });
                Ok(json!({"job_id": id, "pid": pid}))
            }
            "read" => {
                let id = id()?;
                let wait = input["wait_ms"].as_u64().unwrap_or(0).min(50_000);
                let deadline = Instant::now() + Duration::from_millis(wait);
                loop {
                    {
                        let mut jobs = self.0.lock().await;
                        let job = jobs.map.get_mut(&id).ok_or("unknown job_id")?;
                        let status = job.running.child.try_wait().map_err(|e| e.to_string())?;
                        if status.is_some() {
                            job.running.drain().await;
                        }
                        let (out, err) = (&job.running.stdout, &job.running.stderr);
                        if status.is_some()
                            || !out.is_empty()
                            || !err.is_empty()
                            || Instant::now() >= deadline
                        {
                            let done = status.is_some();
                            let reply = json!({
                                "job_id": id, "running": !done,
                                "exit_code": status.and_then(|s| s.code()),
                                "stdout": out.take(done), "stderr": err.take(done)
                            });
                            if done {
                                jobs.map.remove(&id);
                            }
                            return Ok(reply);
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
            "stop" => {
                let id = id()?;
                let mut job = self
                    .0
                    .lock()
                    .await
                    .map
                    .remove(&id)
                    .ok_or("unknown job_id")?;
                job.running.kill_tree().await;
                job.running.drain().await;
                Ok(json!({
                    "job_id": id, "stopped": true,
                    "stdout": job.running.stdout.take(true), "stderr": job.running.stderr.take(true)
                }))
            }
            "list" => {
                let mut jobs = self.0.lock().await;
                let list: Vec<Value> = jobs
                    .map
                    .iter_mut()
                    .map(|(id, job)| {
                        let running = matches!(job.running.child.try_wait(), Ok(None));
                        json!({"job_id": id, "command": job.command, "running": running})
                    })
                    .collect();
                Ok(json!({"jobs": list}))
            }
            _ => Err("action must be start, read, stop or list".into()),
        }
    }
}

#[async_trait]
impl ComputerTool for PowerShellJobTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "windows.powershell.job".into(),
            description: "Run a long PowerShell command in the background (dev servers, builds, watchers). start returns job_id. read returns output produced since the last read and waits up to wait_ms for new output; once a job has finished, read returns its exit_code and forgets it. stop kills the whole process tree. Jobs end when this server exits. At most the latest 1 MB of unread output per stream is kept. list shows all jobs. For a short command use windows_powershell_execute.".into(),
            input_schema: json!({"type":"object","properties":{
                "action":{"type":"string","enum":["start","read","stop","list"],"description":"start needs command; read and stop need job_id; list needs nothing else"},
                "command":{"type":"string","description":"PowerShell source code, for start"},
                "working_directory":{"type":"string","description":"Existing directory to run in, for start"},
                "job_id":{"type":"integer","minimum":1,"description":"Number returned by start, for read and stop"},
                "wait_ms":{"type":"integer","minimum":0,"maximum":50000,"description":"For read: how long to wait for new output; default 0"}
            },"required":["action"],"additionalProperties":false}),
            risk: RiskClass::Privileged,
            capabilities: vec!["shell".into(), "process_execution".into()],
            timeout_ms: Some(60_000),
        }
    }
    async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
        let now = || {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        };
        let started = now();
        let (kind, output, error) = match self.handle(&input).await {
            Ok(value) => (ToolOutcomeKind::Succeeded, value, None),
            Err(message) => (ToolOutcomeKind::Failed, json!({}), Some(message)),
        };
        ToolOutcome {
            kind,
            output,
            error,
            started_unix_ms: started,
            finished_unix_ms: now(),
        }
    }
}
