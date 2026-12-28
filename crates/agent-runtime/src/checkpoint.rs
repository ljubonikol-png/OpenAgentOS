use openagent_core::{TaskId, TaskRecord};
use openagent_model_providers::{ModelMessage, ModelToolCall};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum CheckpointPhase {
    Ready,
    WaitingForApproval,
    InFlight,
    Completed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Checkpoint {
    pub version: u32,
    pub task: TaskRecord,
    pub messages: Vec<ModelMessage>,
    pub calls: VecDeque<ModelToolCall>,
    pub phase: CheckpointPhase,
}

fn path_for(dir: &Path, id: TaskId) -> PathBuf {
    dir.join(format!("{}.json", id.0))
}

pub fn save(dir: &Path, checkpoint: &Checkpoint) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec(checkpoint).map_err(|e| e.to_string())?;
    let temporary = dir.join(format!("{}.tmp", TaskId::new().0));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| e.to_string())?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(temporary, path_for(dir, checkpoint.task.id)).map_err(|e| e.to_string())
}

pub fn load(dir: &Path, id: &str) -> Result<Checkpoint, String> {
    let id: TaskId =
        serde_json::from_value(serde_json::Value::String(id.into())).map_err(|e| e.to_string())?;
    let bytes = fs::read(path_for(dir, id)).map_err(|e| e.to_string())?;
    let checkpoint: Checkpoint = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if checkpoint.version != 1 || checkpoint.task.id != id {
        return Err("Unsupported or mismatched checkpoint".into());
    }
    Ok(checkpoint)
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckpointInfo {
    pub phase: CheckpointPhase,
    pub tool_name: Option<String>,
    pub call_id: Option<String>,
}

pub fn inspect(dir: &Path, id: &str) -> Result<CheckpointInfo, String> {
    let checkpoint = load(dir, id)?;
    let call = checkpoint.calls.front();
    Ok(CheckpointInfo {
        phase: checkpoint.phase,
        tool_name: call.map(|c| c.name.clone()),
        call_id: call.map(|c| c.id.clone()),
    })
}

/// Record a user-verified outcome without executing any tool.
pub fn reconcile(
    dir: &Path,
    id: &str,
    resolution: &str,
    observation: Option<String>,
) -> Result<TaskRecord, String> {
    let mut checkpoint = load(dir, id)?;
    if checkpoint.phase != CheckpointPhase::InFlight {
        return Err("Checkpoint has no in-flight call to reconcile".into());
    }
    if checkpoint.calls.is_empty() {
        return Err("In-flight checkpoint is missing its call".into());
    }
    match resolution {
        "completed" => {
            let observation = observation
                .filter(|s| !s.trim().is_empty())
                .ok_or("A verified outcome is required")?;
            let call = checkpoint.calls.pop_front().ok_or("Missing call")?;
            checkpoint.messages.push(ModelMessage::tool_result(
                call.id,
                serde_json::json!({"status":"user_reconciled","observation":observation})
                    .to_string(),
            ));
            checkpoint.phase = CheckpointPhase::Ready;
            checkpoint.task.status = openagent_core::TaskStatus::Paused;
        }
        "not_executed" => {
            // A later resume evaluates the normal policy again.
            checkpoint.phase = CheckpointPhase::Ready;
            checkpoint.task.status = openagent_core::TaskStatus::Paused;
        }
        "abandon" => {
            checkpoint.phase = CheckpointPhase::Cancelled;
            checkpoint.task.status = openagent_core::TaskStatus::Cancelled;
        }
        _ => return Err("Unknown reconciliation decision".into()),
    }
    checkpoint.task.touch();
    save(dir, &checkpoint)?;
    Ok(checkpoint.task)
}

#[cfg(test)]
mod reconciliation_tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> (PathBuf, TaskId) {
        let task = TaskRecord::new("recovery test");
        let dir = std::env::temp_dir().join(format!("openagent-reconcile-{}", task.id.0));
        let id = task.id;
        let checkpoint = Checkpoint {
            version: 1,
            task,
            messages: vec![ModelMessage::text("user", "recovery test")],
            calls: VecDeque::from([ModelToolCall {
                id: "call-1".into(),
                name: "test.echo".into(),
                arguments: json!({"value":"hello"}),
            }]),
            phase: CheckpointPhase::InFlight,
        };
        save(&dir, &checkpoint).unwrap();
        (dir, id)
    }
    fn cleanup(dir: PathBuf, id: TaskId) {
        fs::remove_file(path_for(&dir, id)).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn completed_records_observation_without_replaying_call() {
        let (dir, id) = fixture();
        let task = reconcile(
            &dir,
            &id.0.to_string(),
            "completed",
            Some("verified result".into()),
        )
        .unwrap();
        assert_eq!(task.status, openagent_core::TaskStatus::Paused);
        let checkpoint = load(&dir, &id.0.to_string()).unwrap();
        assert_eq!(checkpoint.phase, CheckpointPhase::Ready);
        assert!(checkpoint.calls.is_empty());
        assert!(
            checkpoint
                .messages
                .iter()
                .any(|m| m.tool_call_id.as_deref() == Some("call-1"))
        );
        assert!(reconcile(&dir, &id.0.to_string(), "completed", Some("again".into())).is_err());
        cleanup(dir, id);
    }
    #[test]
    fn retry_requires_explicit_decision_and_preserves_call() {
        let (dir, id) = fixture();
        assert!(reconcile(&dir, &id.0.to_string(), "completed", None).is_err());
        reconcile(&dir, &id.0.to_string(), "not_executed", None).unwrap();
        let checkpoint = load(&dir, &id.0.to_string()).unwrap();
        assert_eq!(checkpoint.phase, CheckpointPhase::Ready);
        assert_eq!(checkpoint.calls.front().unwrap().id, "call-1");
        cleanup(dir, id);
    }
    #[test]
    fn abandon_is_terminal() {
        let (dir, id) = fixture();
        reconcile(&dir, &id.0.to_string(), "abandon", None).unwrap();
        assert_eq!(
            load(&dir, &id.0.to_string()).unwrap().phase,
            CheckpointPhase::Cancelled
        );
        cleanup(dir, id);
    }
}
