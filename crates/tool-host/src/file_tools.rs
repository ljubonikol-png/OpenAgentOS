//! Izmena dela fajla i pretraga po imenu ili sadrzaju.
use async_trait::async_trait;
use ignore::{WalkBuilder, overrides::OverrideBuilder};
use openagent_tool_api::{
    ComputerTool, RiskClass, ToolContext, ToolDescriptor, ToolOutcome, ToolOutcomeKind,
};
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn finish(result: Result<Value, String>, started: u128) -> ToolOutcome {
    let (kind, output, error) = match result {
        Ok(value) => (ToolOutcomeKind::Succeeded, value, None),
        Err(message) => (ToolOutcomeKind::Failed, json!({}), Some(message)),
    };
    ToolOutcome {
        kind,
        output,
        error,
        started_unix_ms: started,
        finished_unix_ms: now_ms(),
    }
}

fn text<'a>(input: &'a Value, name: &str) -> Result<&'a str, String> {
    input[name]
        .as_str()
        .ok_or(format!("Required string field '{name}' is missing"))
}

fn replace(content: &str, old: &str, new: &str, all: bool) -> Result<(String, usize), String> {
    if old.is_empty() {
        return Err("old_text must not be empty".into());
    }
    // Model salje \n i za fajlove sa Windows prelomima reda.
    let crlf = content.contains("\r\n") && !old.contains('\r') && !new.contains('\r');
    let (old, new) = if crlf {
        (old.replace('\n', "\r\n"), new.replace('\n', "\r\n"))
    } else {
        (old.to_owned(), new.to_owned())
    };
    match content.matches(&old).count() {
        0 => Err("old_text was not found".into()),
        n if n > 1 && !all => Err(format!(
            "old_text occurs {n} times; add surrounding text or set replace_all"
        )),
        n => Ok((content.replace(&old, &new), n)),
    }
}

pub struct FileEditTool;
#[async_trait]
impl ComputerTool for FileEditTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "filesystem.edit_file".into(),
            description: "Replace an exact piece of text in a UTF-8 file without rewriting the rest. old_text must occur exactly once unless replace_all is true. Windows line endings are preserved. Returns the number of replacements; if the text is missing or ambiguous the file stays unchanged and an error is returned. To create a file or replace all of it use filesystem_write_file.".into(),
            input_schema: json!({"type":"object","properties":{
                "path":{"type":"string","description":"Existing file to change; an absolute path is safest"},
                "old_text":{"type":"string","description":"Exact text to find, including indentation"},
                "new_text":{"type":"string","description":"Text to put in its place; empty deletes old_text"},
                "replace_all":{"type":"boolean","description":"Replace every occurrence; default false"}
            },"required":["path","old_text","new_text"],"additionalProperties":false}),
            risk: RiskClass::ReversibleWrite,
            capabilities: vec!["filesystem.write".into()],
            timeout_ms: Some(30_000),
        }
    }
    async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
        let started = now_ms();
        let edit = async {
            let path = text(&input, "path")?;
            let (old, new) = (text(&input, "old_text")?, text(&input, "new_text")?);
            let all = input["replace_all"].as_bool().unwrap_or(false);
            let content = tokio::fs::read_to_string(path)
                .await
                .map_err(|e| e.to_string())?;
            let (content, count) = replace(&content, old, new, all)?;
            tokio::fs::write(path, content)
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!({"path": path, "replacements": count}))
        };
        finish(edit.await, started)
    }
}

fn search(input: &Value) -> Result<Value, String> {
    const MAX_FILE: u64 = 10 * 1024 * 1024;
    let root = text(input, "path")?;
    if !Path::new(root).exists() {
        return Err("path does not exist".into());
    }
    let limit = input["max_results"].as_u64().unwrap_or(200).clamp(1, 5000) as usize;
    let content = input["content_regex"]
        .as_str()
        .map(|pattern| {
            regex::RegexBuilder::new(pattern)
                .case_insensitive(input["ignore_case"].as_bool().unwrap_or(false))
                .build()
                .map_err(|e| e.to_string())
        })
        .transpose()?;
    let glob = input["name_glob"]
        .as_str()
        .map(|pattern| {
            let mut builder = OverrideBuilder::new(root);
            builder
                .case_insensitive(true)
                .and_then(|b| b.add(pattern))
                .and_then(|b| b.build())
                .map_err(|e| e.to_string())
        })
        .transpose()?;
    let filters = !input["include_ignored"].as_bool().unwrap_or(false);
    let deadline = Instant::now() + Duration::from_secs(50);
    let (mut results, mut skipped, mut truncated) = (Vec::new(), 0, false);
    'walk: for entry in WalkBuilder::new(root).standard_filters(filters).build() {
        if Instant::now() >= deadline {
            truncated = true;
            break;
        }
        let Ok(entry) = entry else {
            skipped += 1;
            continue;
        };
        let is_dir = entry.file_type().is_some_and(|t| t.is_dir());
        if let Some(glob) = &glob {
            if !glob.matched(entry.path(), is_dir).is_whitelist() {
                continue;
            }
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let Some(regex) = &content else {
            if results.len() == limit {
                truncated = true;
                break;
            }
            results.push(json!({"path": entry.path(), "is_directory": is_dir, "size": size}));
            continue;
        };
        if is_dir {
            continue;
        }
        let bytes = match std::fs::read(entry.path()) {
            Ok(bytes) if size <= MAX_FILE && !bytes.iter().take(8192).any(|b| *b == 0) => bytes,
            _ => {
                skipped += 1;
                continue;
            }
        };
        for (number, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            if regex.is_match(line) {
                if results.len() == limit {
                    truncated = true;
                    break 'walk;
                }
                let shown: String = line.chars().take(300).collect();
                results.push(json!({"path": entry.path(), "line": number + 1, "text": shown}));
            }
        }
    }
    Ok(
        json!({"count": results.len(), "results": results, "truncated": truncated, "skipped": skipped}),
    )
}

pub struct FileSearchTool;
#[async_trait]
impl ComputerTool for FileSearchTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "filesystem.search".into(),
            description: "Search a directory tree by file name (name_glob, e.g. *.rs or src/**/*.ts) and/or by line content (content_regex). Hidden files and files excluded by .gitignore are skipped unless include_ignored is true. Binary files and files over 10 MB are not searched by content; skipped counts them. With content_regex the results are matching lines with path, line number and text; without it they are paths with size. truncated is true when max_results or the 50 second limit was reached. To list a single directory use filesystem_list_directory.".into(),
            input_schema: json!({"type":"object","properties":{
                "path":{"type":"string","description":"Directory to search, subdirectories included"},
                "name_glob":{"type":"string","description":"Glob for the file name or relative path, ignoring case"},
                "content_regex":{"type":"string","description":"Rust-style regular expression matched against each line"},
                "ignore_case":{"type":"boolean","description":"Applies to content_regex"},
                "include_ignored":{"type":"boolean","description":"Also search hidden files and files excluded by .gitignore; default false"},
                "max_results":{"type":"integer","minimum":1,"maximum":5000,"description":"Stop after this many results; default 200"}
            },"required":["path"],"additionalProperties":false}),
            risk: RiskClass::ReadOnly,
            capabilities: vec!["filesystem.read".into()],
            timeout_ms: Some(60_000),
        }
    }
    async fn execute(&self, input: Value, _context: ToolContext) -> ToolOutcome {
        let started = now_ms();
        let result = tokio::task::spawn_blocking(move || search(&input)).await;
        finish(
            result.unwrap_or_else(|error| Err(error.to_string())),
            started,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_requires_unique_match_and_keeps_crlf() {
        assert!(replace("a a", "a", "b", false).is_err());
        assert!(replace("a", "x", "b", false).is_err());
        assert!(replace("a", "", "b", true).is_err());
        assert_eq!(replace("a a", "a", "b", true).unwrap(), ("b b".into(), 2));
        assert_eq!(
            replace("x\r\ny\r\n", "x\ny", "1\n2", false).unwrap().0,
            "1\r\n2\r\n"
        );
    }

    #[test]
    fn search_finds_names_and_content() {
        let dir = std::env::temp_dir().join(format!("oa-search-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.txt"), "jedan\nDva čšž\n").unwrap();
        std::fs::write(dir.join("b.bin"), b"Dva\0").unwrap();
        let by_name = search(&json!({"path": dir, "name_glob": "*.TXT"})).unwrap();
        assert_eq!(by_name["count"], 1);
        let by_content =
            search(&json!({"path": dir, "content_regex": "dva", "ignore_case": true})).unwrap();
        assert_eq!(by_content["count"], 1);
        assert_eq!(by_content["results"][0]["line"], 2);
        assert_eq!(by_content["skipped"], 1);
        let limited = search(&json!({"path": dir, "max_results": 1})).unwrap();
        assert_eq!(limited["truncated"], true);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
