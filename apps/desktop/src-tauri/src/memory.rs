use openagent_core::{TaskId, unix_ms};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryNote {
    pub id: TaskId,
    pub text: String,
    pub created_unix_ms: u128,
}

fn directory() -> Result<PathBuf, String> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is unavailable")?;
    Ok(PathBuf::from(root).join("OpenAgentOS").join("notes"))
}

fn save_at(dir: &Path, text: String) -> Result<MemoryNote, String> {
    if text.trim().is_empty() {
        return Err("Note cannot be empty".into());
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let note = MemoryNote {
        id: TaskId::new(),
        text,
        created_unix_ms: unix_ms(),
    };
    let bytes = serde_json::to_vec(&note).map_err(|e| e.to_string())?;
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dir.join(format!("{}.json", note.id.0)))
        .map_err(|e| e.to_string())?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_data())
        .map_err(|e| e.to_string())?;
    Ok(note)
}

fn list_at(dir: &Path) -> Result<Vec<MemoryNote>, String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut notes = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        notes.push(serde_json::from_slice::<MemoryNote>(&bytes).map_err(|e| e.to_string())?);
    }
    notes.sort_by_key(|note| std::cmp::Reverse(note.created_unix_ms));
    Ok(notes)
}

pub fn add(text: String) -> Result<MemoryNote, String> {
    save_at(&directory()?, text)
}
pub fn list() -> Result<Vec<MemoryNote>, String> {
    list_at(&directory()?)
}

pub fn selected_context(ids: &[String]) -> Result<Option<String>, String> {
    if ids.is_empty() {
        return Ok(None);
    }
    let notes = list()?;
    let mut selected = Vec::new();
    for id in ids {
        let note = notes
            .iter()
            .find(|note| note.id.0.to_string() == *id)
            .ok_or("Selected memory note was not found")?;
        selected.push(note.text.clone());
    }
    Ok(Some(selected.join("\n\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_round_trip() {
        let dir = std::env::temp_dir().join(format!("openagent-notes-test-{}", TaskId::new().0));
        let note = save_at(&dir, "Project reference".into()).unwrap();
        let notes = list_at(&dir).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].id, note.id);
        assert_eq!(notes[0].text, "Project reference");
        fs::remove_file(dir.join(format!("{}.json", note.id.0))).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn empty_notes_are_rejected() {
        let dir = std::env::temp_dir().join(format!("openagent-notes-test-{}", TaskId::new().0));
        assert!(save_at(&dir, "  ".into()).is_err());
    }
}
