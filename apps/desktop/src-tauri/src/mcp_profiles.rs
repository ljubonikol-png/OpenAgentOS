use openagent_core::TaskId;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpProfile {
    pub id: TaskId,
    pub name: String,
    pub endpoint: String,
}

fn directory() -> Result<PathBuf, String> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is unavailable")?;
    Ok(PathBuf::from(root).join("OpenAgentOS").join("mcp-profiles"))
}

fn validate_endpoint(endpoint: &str) -> Result<(), String> {
    let url = url::Url::parse(endpoint).map_err(|e| e.to_string())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("Endpoint must be an HTTP or HTTPS URL".into());
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "Profile endpoints cannot contain user information, queries or fragments".into(),
        );
    }
    Ok(())
}

fn add_at(dir: &std::path::Path, name: String, endpoint: String) -> Result<McpProfile, String> {
    if name.trim().is_empty() {
        return Err("Profile name cannot be empty".into());
    }
    validate_endpoint(&endpoint)?;
    let profile = McpProfile {
        id: TaskId::new(),
        name: name.trim().into(),
        endpoint,
    };
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec(&profile).map_err(|e| e.to_string())?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(format!("{}.json", profile.id.0)))
        .map_err(|e| e.to_string())?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_data())
        .map_err(|e| e.to_string())?;
    Ok(profile)
}

fn list_at(dir: &std::path::Path) -> Result<Vec<McpProfile>, String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut profiles = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        profiles.push(serde_json::from_slice::<McpProfile>(&bytes).map_err(|e| e.to_string())?);
    }
    profiles.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(profiles)
}

pub fn add(name: String, endpoint: String) -> Result<McpProfile, String> {
    add_at(&directory()?, name, endpoint)
}
pub fn list() -> Result<Vec<McpProfile>, String> {
    list_at(&directory()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_round_trip() {
        let dir = std::env::temp_dir().join(format!("openagent-mcp-profiles-{}", TaskId::new().0));
        let profile = add_at(&dir, "Example".into(), "https://example.com/mcp".into()).unwrap();
        let profiles = list_at(&dir).unwrap();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].id, profile.id);
        fs::remove_file(dir.join(format!("{}.json", profile.id.0))).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn rejects_non_profile_urls() {
        assert!(validate_endpoint("https://user@example.com/mcp").is_err());
        assert!(validate_endpoint("https://example.com/mcp?key=value").is_err());
        assert!(validate_endpoint("file:///tmp/mcp").is_err());
    }
}
