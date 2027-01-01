use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, io::Write, path::PathBuf, sync::Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    LocalAuthenticated {
        port: u16,
    },
    Http {
        endpoint: String,
    },
    Stdio {
        executable: String,
        #[serde(default)]
        args: Vec<String>,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub target: Target,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct ResultEntry {
    pub timestamp_ms: u128,
    pub tool: String,
    pub result: Value,
}

fn root() -> Result<PathBuf, String> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA unavailable")?)
            .join("OpenAgentOS"),
    )
}

#[tauri::command]
pub fn profiles() -> Result<Vec<Profile>, String> {
    let mut result: Vec<_> = crate::mcp_profiles::list()?
        .into_iter()
        .map(|p| Profile {
            id: p.id.0.to_string(),
            name: p.name,
            target: Target::Http {
                endpoint: p.endpoint,
            },
        })
        .collect();
    let entries = match fs::read_dir(root()?.join("mcp-stdio-profiles")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(result),
        Err(e) => return Err(e.to_string()),
    };
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            result.push(
                serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?,
            );
        }
    }
    Ok(result)
}
#[tauri::command]
pub fn save_profile(name: String, target: Target) -> Result<Profile, String> {
    if name.trim().is_empty() {
        return Err("Profile name is required".into());
    }
    if matches!(&target, Target::LocalAuthenticated { .. }) {
        return Err("Local authenticated target cannot be saved as a profile".into());
    }
    if let Target::Http { endpoint } = &target {
        let p = crate::mcp_profiles::add(name, endpoint.clone())?;
        return Ok(Profile {
            id: p.id.0.to_string(),
            name: p.name,
            target,
        });
    }
    if let Target::Stdio { executable, .. } = &target {
        if executable.trim().is_empty() {
            return Err("Executable path is required".into());
        }
    }
    let p = Profile {
        id: openagent_core::TaskId::new().0.to_string(),
        name: name.trim().into(),
        target,
    };
    let dir = root()?.join("mcp-stdio-profiles");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dir.join(format!("{}.json", p.id)))
        .map_err(|e| e.to_string())?;
    file.write_all(&serde_json::to_vec(&p).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(p)
}

static HISTORY_LOCK: Mutex<()> = Mutex::new(());
pub fn save_result(tool: String, result: Value) -> Result<(), String> {
    let _guard = HISTORY_LOCK.lock().map_err(|e| e.to_string())?;
    let dir = root()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let entry = ResultEntry {
        timestamp_ms: openagent_core::unix_ms(),
        tool,
        result,
    };
    let mut line = serde_json::to_vec(&entry).map_err(|e| e.to_string())?;
    line.push(b'\n');
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("mcp-console-history.jsonl"))
        .and_then(|mut f| f.write_all(&line))
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub fn history() -> Result<Vec<ResultEntry>, String> {
    let _guard = HISTORY_LOCK.lock().map_err(|e| e.to_string())?;
    let data = match fs::read_to_string(root()?.join("mcp-console-history.jsonl")) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.to_string()),
    };
    Ok(data
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .rev()
        .collect())
}
#[tauri::command]
pub fn bundled_target() -> Result<Target, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let installed = exe
        .parent()
        .ok_or("Application directory unavailable")?
        .join(format!("openagent-mcp{}", std::env::consts::EXE_SUFFIX));
    let path = if installed.is_file() {
        installed
    } else if cfg!(debug_assertions) {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("binaries")
            .join(format!(
                "openagent-mcp-{}{}",
                env!("OPENAGENT_TARGET"),
                std::env::consts::EXE_SUFFIX
            ))
    } else {
        return Err("Bundled MCP server not found".into());
    };
    Ok(Target::Stdio {
        executable: path.to_string_lossy().into_owned(),
        args: vec![],
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_authenticated_round_trip() {
        let target = Target::LocalAuthenticated { port: 3003 };
        let value = serde_json::to_value(&target).unwrap();
        assert_eq!(value["kind"], "localauthenticated");
        assert_eq!(value["port"], 3003);
        assert!(matches!(
            serde_json::from_value::<Target>(value).unwrap(),
            Target::LocalAuthenticated { port: 3003 }
        ));
    }

    #[test]
    fn targets_round_trip() {
        let target = Target::Stdio {
            executable: "server.exe".into(),
            args: vec!["example".into()],
        };
        let value = serde_json::to_value(target).unwrap();
        assert_eq!(value["kind"], "stdio");
        assert!(matches!(
            serde_json::from_value::<Target>(value).unwrap(),
            Target::Stdio { .. }
        ));
    }
    #[test]
    fn result_entry_round_trips() {
        let entry = ResultEntry {
            timestamp_ms: 42,
            tool: "example".into(),
            result: serde_json::json!({"value":1}),
        };
        let copy: ResultEntry =
            serde_json::from_slice(&serde_json::to_vec(&entry).unwrap()).unwrap();
        assert_eq!(copy.result["value"], 1);
        assert_eq!(copy.tool, "example");
    }
}
