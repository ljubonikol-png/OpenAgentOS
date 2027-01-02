//! Korisnicka pravila (policy.json) i zapis svake radnje (audit-GGGG-MM.jsonl).
//! Pravila se citaju samo pri pokretanju, da izmena u toku rada ne bi olabavila sesiju.
use openagent_tool_api::{RiskClass, ToolDescriptor};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::Write,
    path::{Component, Path, PathBuf, Prefix},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct PolicyFile {
    deny_tools: Vec<String>,
    read_only: bool,
    allow_paths: Vec<PathBuf>,
    deny_paths: Vec<PathBuf>,
    audit_log: Option<bool>,
}

#[derive(Default)]
struct Policy {
    deny_tools: Vec<String>,
    read_only: bool,
    allow_paths: Vec<PathBuf>,
    deny_paths: Vec<PathBuf>,
}

pub struct Guard {
    home: PathBuf,
    /// Err: policy.json postoji, ali ne valja. Tada se odbija svaki poziv.
    policy: Result<Policy, String>,
    audit: bool,
    next: AtomicU64,
}

/// Apsolutna putanja bez linkova. Deo koji jos ne postoji dodaje se na kraj.
fn resolve(path: &Path) -> Result<PathBuf, String> {
    let fail = |e: &dyn std::fmt::Display| format!("cannot resolve {}: {e}", path.display());
    let absolute = std::path::absolute(path).map_err(|e| fail(&e))?;
    let (mut head, mut tail) = (absolute.as_path(), Vec::new());
    let resolved = loop {
        match head.canonicalize() {
            Ok(mut real) => {
                real.extend(tail.iter().rev());
                break real;
            }
            // Link ka nepostojecem cilju: upis bi napravio fajl tamo gde link vodi.
            Err(e) if head.symlink_metadata().is_ok() => return Err(fail(&e)),
            Err(e) => {
                let (Some(name), Some(parent)) = (head.file_name(), head.parent()) else {
                    return Err(fail(&e));
                };
                tail.push(name.to_owned());
                head = parent;
            }
        }
    };
    // "fajl::$DATA" bi zaobisao poredjenje imena.
    let stream =
        |c: Component| matches!(c, Component::Normal(n) if n.to_string_lossy().contains(':'));
    if cfg!(windows) && resolved.components().any(stream) {
        return Err(fail(&"alternate data streams are not supported"));
    }
    Ok(resolved)
}

fn within(path: &Path, base: &Path) -> bool {
    let key = |c: Component| {
        let text = c.as_os_str().to_string_lossy().into_owned();
        if cfg!(windows) {
            text.to_lowercase()
        } else {
            text
        }
    };
    let mut parts = path.components().map(key);
    base.components()
        .map(key)
        .all(|part| parts.next() == Some(part))
}

fn is_network(path: &Path) -> bool {
    matches!(path.components().next(), Some(Component::Prefix(p))
        if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)))
}

impl Policy {
    fn parse(text: &str, tools: &[String]) -> Result<(Self, bool), String> {
        let text = text.trim_start_matches('\u{feff}').trim_start();
        // serde bi i niz prihvatio kao strukturu, pa bi [] znacilo "bez ogranicenja".
        if !text.starts_with('{') {
            return Err("expected a JSON object".into());
        }
        let file: PolicyFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if let Some(name) = file.deny_tools.iter().find(|n| !tools.contains(n)) {
            return Err(format!("deny_tools: unknown tool {name}"));
        }
        let paths = |list: Vec<PathBuf>| -> Result<Vec<PathBuf>, String> {
            list.iter()
                .map(|p| {
                    if p.is_absolute() {
                        resolve(p)
                    } else {
                        Err(format!("{} is not an absolute path", p.display()))
                    }
                })
                .collect()
        };
        let policy = Self {
            deny_tools: file.deny_tools,
            read_only: file.read_only,
            allow_paths: paths(file.allow_paths)?,
            deny_paths: paths(file.deny_paths)?,
        };
        Ok((policy, file.audit_log.unwrap_or(true)))
    }

    fn check_path(&self, path: &Path) -> Result<(), String> {
        let inside = |list: &[PathBuf]| list.iter().any(|base| within(path, base));
        if inside(&self.deny_paths) {
            return Err("path is in deny_paths".into());
        }
        if !self.allow_paths.is_empty() {
            return if inside(&self.allow_paths) {
                Ok(())
            } else {
                Err("path is not in allow_paths".into())
            };
        }
        // \\localhost\D$ vodi do istog foldera pod drugim imenom.
        if !self.deny_paths.is_empty() && is_network(path) {
            return Err("network paths need an allow_paths entry when deny_paths is used".into());
        }
        Ok(())
    }
}

impl Guard {
    pub fn load(tools: &[String]) -> Self {
        let home = std::env::var_os("OPENAGENT_MCP_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                let base = std::env::var_os("LOCALAPPDATA")?;
                Some(Path::new(&base).join("OpenAgentOS").join("mcp"))
            })
            .unwrap_or_else(|| std::env::temp_dir().join("openagent-mcp"));
        Self::at(home, tools)
    }

    fn at(home: PathBuf, tools: &[String]) -> Self {
        // Folder mora da postoji pre poredjenja putanja.
        if let Err(e) = std::fs::create_dir_all(&home) {
            eprintln!("{}: {e}", home.display());
        }
        let home = resolve(&home).unwrap_or(home);
        let file = home.join("policy.json");
        let loaded = match std::fs::read_to_string(&file) {
            Ok(text) => Policy::parse(&text, tools),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Policy::default(), true)),
            Err(e) => Err(e.to_string()),
        };
        let (policy, audit) = match loaded {
            Ok((policy, audit)) => (Ok(policy), audit),
            Err(e) => (Err(format!("{} is not valid: {e}", file.display())), true),
        };
        Self {
            home,
            policy,
            audit,
            next: AtomicU64::new(1),
        }
    }

    /// Alat koji pravila zabranjuju ne prikazuje se modelu.
    pub fn tool_allowed(&self, name: &str, tool: &ToolDescriptor) -> Result<(), String> {
        let policy = self.policy.as_ref().map_err(Clone::clone)?;
        if policy.deny_tools.iter().any(|n| n == name) {
            return Err(format!("{name} is in deny_tools"));
        }
        if policy.read_only && tool.risk != RiskClass::ReadOnly {
            return Err(format!("{name} is blocked by read_only"));
        }
        Ok(())
    }

    pub fn visible(&self, name: &str, tool: &ToolDescriptor) -> bool {
        // Uz neispravna pravila alati ostaju vidljivi, da poziv vrati objasnjenje.
        self.policy.is_err() || self.tool_allowed(name, tool).is_ok()
    }

    pub fn check(&self, name: &str, tool: &ToolDescriptor, input: &Value) -> Result<(), String> {
        self.tool_allowed(name, tool)?;
        let policy = self.policy.as_ref().map_err(Clone::clone)?;
        let Some(path) = input["path"]
            .as_str()
            .filter(|_| name.starts_with("filesystem_"))
        else {
            return Ok(());
        };
        let path = resolve(Path::new(path))?;
        if tool.risk != RiskClass::ReadOnly && within(&path, &self.home) {
            return Err("the policy and audit folder cannot be changed".into());
        }
        policy.check_path(&path)
    }

    /// Pretraga moze da krene iznad zabranjenog foldera ili da naidje na link ka njemu.
    pub fn filter_search(&self, output: &mut Value) {
        let Ok(policy) = &self.policy else { return };
        if policy.deny_paths.is_empty() && policy.allow_paths.is_empty() {
            return;
        }
        let Some(results) = output["results"].as_array_mut() else {
            return;
        };
        results.retain(|item| {
            item["path"]
                .as_str()
                .is_some_and(|p| resolve(Path::new(p)).is_ok_and(|p| policy.check_path(&p).is_ok()))
        });
        output["count"] = json!(output["results"].as_array().map_or(0, Vec::len));
    }

    pub fn next_call(&self) -> String {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        format!("{}-{number}", std::process::id())
    }

    pub fn log(&self, call: &str, event: &str, tool: &str, details: Value) {
        if !self.audit {
            return;
        }
        let time = timestamp();
        let file = self.home.join(format!("audit-{}.jsonl", &time[..7]));
        let mut entry = json!({"time": time, "call": call, "event": event, "tool": tool});
        if let (Some(entry), Value::Object(details)) = (entry.as_object_mut(), details) {
            entry.extend(details);
        }
        // Jedan write_all u append rezimu: vise servera moze da deli fajl.
        let written = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
            .and_then(|mut f| f.write_all(format!("{entry}\n").as_bytes()));
        if let Err(e) = written {
            eprintln!("audit {}: {e}", file.display());
        }
    }

    /// Tekst za --check-policy; Err znaci da server odbija sve pozive.
    pub fn report(&self) -> Result<String, String> {
        let policy = self.policy.as_ref().map_err(Clone::clone)?;
        let mut text = format!(
            "folder: {}\ndeny_tools: {:?}\nread_only: {}\nallow_paths: {:?}\ndeny_paths: {:?}\naudit_log: {}",
            self.home.display(),
            policy.deny_tools,
            policy.read_only,
            policy.allow_paths,
            policy.deny_paths,
            self.audit
        );
        let paths = !policy.allow_paths.is_empty() || !policy.deny_paths.is_empty();
        let open: Vec<_> = UNRESTRICTED
            .iter()
            .filter(|n| !policy.read_only && !policy.deny_tools.iter().any(|d| d == *n))
            .collect();
        if paths && !open.is_empty() {
            text += &format!("\nWARNING: folder rules do not limit these tools: {open:?}");
        }
        Ok(text)
    }
}

/// Alati koji mogu do svakog fajla bez obzira na pravila za foldere.
const UNRESTRICTED: [&str; 4] = [
    "windows_powershell_execute",
    "windows_powershell_job",
    "process_start",
    "windows_desktop",
];

/// Argumenti za zapis: sadrzaj fajlova i otkucan tekst se ne cuvaju, samo duzina.
pub fn summarize(input: &Value) -> Value {
    const PRIVATE: [&str; 6] = ["content", "old_text", "new_text", "text", "value", "keys"];
    let Some(fields) = input.as_object() else {
        return Value::Null;
    };
    fields
        .iter()
        .map(|(name, value)| {
            let shown = match value.as_str() {
                Some(text) if PRIVATE.contains(&name.as_str()) => {
                    json!(format!("<{} characters>", text.chars().count()))
                }
                Some(text) if text.chars().count() > 1000 => {
                    json!(text.chars().take(1000).collect::<String>() + "...")
                }
                _ => value.clone(),
            };
            (name.clone(), shown)
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

/// UTC, npr. 2027-01-02T10:21:14Z
fn timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format_time(seconds)
}

fn format_time(seconds: u64) -> String {
    // Dani od 1970. u datum (Howard Hinnant, civil_from_days).
    let days = seconds / 86_400 + 719_468;
    let (era, doe) = (days / 146_097, days % 146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    let (h, m, s) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("oa-guard-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("home")).unwrap();
            std::fs::create_dir_all(dir.join("open/secret")).unwrap();
            Self(dir)
        }
        fn guard(&self, policy: Value) -> Guard {
            std::fs::write(self.0.join("home/policy.json"), policy.to_string()).unwrap();
            let tools = ["filesystem_read_file", "filesystem_write_file", "shell"];
            Guard::at(self.0.join("home"), &tools.map(String::from))
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tool(risk: RiskClass) -> ToolDescriptor {
        ToolDescriptor {
            name: String::new(),
            description: String::new(),
            input_schema: json!({}),
            risk,
            capabilities: vec![],
            timeout_ms: None,
        }
    }
    fn read(guard: &Guard, path: PathBuf) -> Result<(), String> {
        let tool = tool(RiskClass::ReadOnly);
        guard.check("filesystem_read_file", &tool, &json!({"path": path}))
    }
    fn write(guard: &Guard, path: PathBuf) -> Result<(), String> {
        let tool = tool(RiskClass::ReversibleWrite);
        guard.check("filesystem_write_file", &tool, &json!({"path": path}))
    }

    #[test]
    fn deny_paths_cover_children_and_traversal_but_not_siblings() {
        let dir = Dir::new("deny");
        let guard = dir.guard(json!({"deny_paths": [dir.0.join("open/secret")]}));
        assert!(read(&guard, dir.0.join("open/secret/a.txt")).is_err());
        assert!(write(&guard, dir.0.join("open/secret/new/b.txt")).is_err());
        assert!(read(&guard, dir.0.join("home/../open/secret")).is_err());
        assert!(read(&guard, dir.0.join("open/secrets.txt")).is_ok());
        assert!(read(&guard, dir.0.join("open/a.txt")).is_ok());
    }

    #[test]
    fn allow_paths_block_everything_else() {
        let dir = Dir::new("allow");
        let guard = dir.guard(json!({
            "allow_paths": [dir.0.join("open")], "deny_paths": [dir.0.join("open/secret")]
        }));
        assert!(write(&guard, dir.0.join("open/a.txt")).is_ok());
        assert!(read(&guard, dir.0.join("open/secret/a.txt")).is_err());
        assert!(read(&guard, dir.0.join("home")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_followed_before_checking() {
        let dir = Dir::new("link");
        let guard = dir.guard(json!({"deny_paths": [dir.0.join("open/secret")]}));
        std::os::unix::fs::symlink(dir.0.join("open/secret"), dir.0.join("open/link")).unwrap();
        std::os::unix::fs::symlink(dir.0.join("open/secret/new"), dir.0.join("open/gone")).unwrap();
        assert!(read(&guard, dir.0.join("open/link/a.txt")).is_err());
        assert!(write(&guard, dir.0.join("open/gone")).is_err());
    }

    #[test]
    fn policy_folder_is_readable_but_not_writable() {
        let dir = Dir::new("self");
        let guard = dir.guard(json!({}));
        assert!(write(&guard, dir.0.join("home/policy.json")).is_err());
        assert!(read(&guard, dir.0.join("home/policy.json")).is_ok());
    }

    #[test]
    fn invalid_policy_blocks_every_call() {
        let dir = Dir::new("bad");
        for policy in [
            json!({"deny_path": []}),
            json!({"deny_tools": ["nema_ga"]}),
            json!({"deny_paths": ["relative"]}),
            json!([]),
        ] {
            let guard = dir.guard(policy);
            assert!(read(&guard, dir.0.join("open")).is_err());
            assert!(guard.report().is_err());
        }
    }

    #[test]
    fn tool_rules() {
        let dir = Dir::new("tools");
        let guard = dir.guard(json!({"deny_tools": ["shell"]}));
        assert!(!guard.visible("shell", &tool(RiskClass::ReadOnly)));
        let guard = dir.guard(json!({"read_only": true}));
        assert!(!guard.visible("shell", &tool(RiskClass::Privileged)));
        assert!(guard.visible("filesystem_read_file", &tool(RiskClass::ReadOnly)));
    }

    #[test]
    fn search_results_from_denied_folders_are_removed() {
        let dir = Dir::new("search");
        let guard = dir.guard(json!({"deny_paths": [dir.0.join("open/secret")]}));
        let mut output = json!({"count": 2, "results": [
            {"path": dir.0.join("open/a.txt")}, {"path": dir.0.join("open/secret/b.txt")}
        ]});
        guard.filter_search(&mut output);
        assert_eq!(output["count"], 1);
    }

    #[test]
    fn log_hides_content_and_formats_time() {
        let shown = summarize(&json!({"path": "a", "content": "čšž", "command": "x".repeat(2000)}));
        assert_eq!(shown["path"], "a");
        assert_eq!(shown["content"], "<3 characters>");
        assert_eq!(shown["command"].as_str().unwrap().len(), 1003);
        assert_eq!(format_time(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_time(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(format_time(1_798_884_074), "2027-01-02T10:01:14Z");
    }
}
