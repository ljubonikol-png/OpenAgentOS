use openagent_core::TaskRecord;
use serde::Serialize;
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

static HISTORY_LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize)]
pub struct HistoryReport {
    pub tasks: Vec<TaskRecord>,
    pub invalid_lines: usize,
}

fn history_path() -> Result<PathBuf, String> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is unavailable")?;
    Ok(PathBuf::from(root)
        .join("OpenAgentOS")
        .join("history.jsonl"))
}

fn append_at(path: &Path, task: &TaskRecord) -> Result<(), String> {
    fs::create_dir_all(path.parent().ok_or("Invalid history path")?).map_err(|e| e.to_string())?;
    let mut line = serde_json::to_vec(task).map_err(|e| e.to_string())?;
    line.push(b'\n');
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > 0 {
        file.seek(SeekFrom::End(-1)).map_err(|e| e.to_string())?;
        let mut last = [0];
        file.read_exact(&mut last).map_err(|e| e.to_string())?;
        if last[0] != b'\n' {
            file.write_all(b"\n").map_err(|e| e.to_string())?;
        }
    }
    file.write_all(&line).map_err(|e| e.to_string())?;
    file.sync_data().map_err(|e| e.to_string())
}

fn report_at(path: &Path) -> Result<HistoryReport, String> {
    let contents = match fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.to_string()),
    };
    let mut tasks = HashMap::new();
    let mut invalid_lines = 0;
    for line in contents
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        match serde_json::from_slice::<TaskRecord>(line) {
            Ok(task) => {
                tasks.insert(task.id.0, task);
            }
            Err(_) => {
                invalid_lines += 1;
            }
        }
    }
    let mut tasks: Vec<_> = tasks.into_values().collect();
    tasks.sort_by_key(|task| std::cmp::Reverse(task.created_unix_ms));
    Ok(HistoryReport {
        tasks,
        invalid_lines,
    })
}

pub fn append(task: &TaskRecord) -> Result<(), String> {
    let _guard = HISTORY_LOCK.lock().map_err(|e| e.to_string())?;
    append_at(&history_path()?, task)
}

pub fn report() -> Result<HistoryReport, String> {
    let _guard = HISTORY_LOCK.lock().map_err(|e| e.to_string())?;
    report_at(&history_path()?)
}

pub fn list() -> Result<Vec<TaskRecord>, String> {
    Ok(report()?.tasks)
}

fn recover_at(path: &Path) -> Result<usize, String> {
    use openagent_core::TaskStatus;
    let report = report_at(path)?;
    let mut recovered = 0;
    for mut task in report.tasks {
        if matches!(
            task.status,
            TaskStatus::Queued
                | TaskStatus::Planning
                | TaskStatus::Running
                | TaskStatus::WaitingForApproval
        ) {
            task.status = TaskStatus::Paused;
            task.touch();
            append_at(path, &task)?;
            recovered += 1;
        }
    }
    Ok(recovered)
}

pub fn recover_interrupted() -> Result<usize, String> {
    let _guard = HISTORY_LOCK.lock().map_err(|e| e.to_string())?;
    recover_at(&history_path()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use openagent_core::TaskStatus;

    #[test]
    fn recovers_records_after_a_partial_write() {
        let task = TaskRecord::new("history test");
        let path = std::env::temp_dir().join(format!("openagent-history-{}.jsonl", task.id.0));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .unwrap();
        file.write_all(b"{incomplete").unwrap();
        drop(file);
        append_at(&path, &task).unwrap();
        let report = report_at(&path).unwrap();
        assert_eq!(report.invalid_lines, 1);
        assert_eq!(report.tasks.len(), 1);
        assert_eq!(report.tasks[0].id, task.id);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn interrupted_tasks_are_paused_once() {
        let mut task = TaskRecord::new("interrupted");
        let path = std::env::temp_dir().join(format!("openagent-history-{}.jsonl", task.id.0));
        task.status = TaskStatus::Running;
        append_at(&path, &task).unwrap();
        assert_eq!(recover_at(&path).unwrap(), 1);
        assert_eq!(recover_at(&path).unwrap(), 0);
        assert_eq!(
            report_at(&path).unwrap().tasks[0].status,
            TaskStatus::Paused
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn latest_record_wins() {
        let mut task = TaskRecord::new("status test");
        let path = std::env::temp_dir().join(format!("openagent-history-{}.jsonl", task.id.0));
        append_at(&path, &task).unwrap();
        task.status = TaskStatus::Completed;
        append_at(&path, &task).unwrap();
        let report = report_at(&path).unwrap();
        assert_eq!(report.tasks.len(), 1);
        assert_eq!(report.tasks[0].status, TaskStatus::Completed);
        assert_eq!(report.invalid_lines, 0);
        fs::remove_file(path).unwrap();
    }
}
