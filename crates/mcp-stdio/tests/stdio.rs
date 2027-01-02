//! Prava serverska binarka preko stdin/stdout, kako je pokrecu klijenti.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct Server {
    home: std::path::PathBuf,
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Server {
    fn start() -> Self {
        Self::with_policy(json!({}))
    }
    fn with_policy(policy: Value) -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!("oa-stdio-{}-{number}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("policy.json"), policy.to_string()).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_deskruka"))
            .env("DESKRUKA_DIR", &home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (stdin, stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        Self {
            home,
            child,
            stdin,
            stdout: BufReader::new(stdout),
        }
    }
    /// Svaki red na stdout-u mora biti ispravan JSON-RPC.
    fn request(&mut self, method: &str, params: Value) -> Value {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        writeln!(self.stdin, "{message}").unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|_| panic!("nije JSON-RPC: {line:?}"))
    }
    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let reply = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

#[test]
fn negotiates_protocol_version() {
    let mut server = Server::start();
    for (asked, expected) in [
        ("2024-11-05", "2024-11-05"),
        ("2025-06-18", "2025-06-18"),
        ("BOGUS", "2025-11-25"),
    ] {
        let reply = server.request("initialize", json!({"protocolVersion": asked}));
        assert_eq!(reply["result"]["protocolVersion"], expected);
    }
}

#[test]
fn every_tool_has_title_and_object_schema() {
    let reply = Server::start().request("tools/list", json!({}));
    let tools = reply["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 12);
    for tool in tools {
        for (name, field) in tool["inputSchema"]["properties"].as_object().unwrap() {
            assert!(field["description"].is_string(), "{}: {name}", tool["name"]);
        }
        assert!(!tool["annotations"]["title"].as_str().unwrap().is_empty());
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert!(!tool["name"].as_str().unwrap().contains('.'));
    }
}

#[test]
fn policy_hides_and_blocks_tools_and_writes_audit_log() {
    let mut server = Server::with_policy(json!({"deny_tools": ["process_terminate"]}));
    let listed = server.request("tools/list", json!({})).to_string();
    let has = |name: &str| listed.contains(&format!("\"name\":\"{name}\""));
    assert!(!has("process_terminate") && has("process_list"));
    let blocked = server.call("process_terminate", json!({"pid": 4_000_000_000_u32}));
    assert!(
        blocked["error"]
            .as_str()
            .unwrap()
            .starts_with("Blocked by user policy")
    );
    server.call("process_list", json!({"limit": 1}));
    let log: Vec<Value> = std::fs::read_dir(&server.home)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "jsonl"))
        .flat_map(|path| {
            let text = std::fs::read_to_string(path).unwrap();
            text.lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect::<Vec<Value>>()
        })
        .collect();
    let events: Vec<_> = log.iter().map(|e| e["event"].as_str().unwrap()).collect();
    assert_eq!(events, ["denied", "call", "result"]);
    assert_eq!(log[1]["call"], log[2]["call"]);
}

#[test]
fn broken_policy_blocks_calls_with_an_explanation() {
    let mut server = Server::with_policy(json!({"deny_tool": []}));
    let reply = server.call("process_list", json!({}));
    assert!(
        reply["error"]
            .as_str()
            .unwrap()
            .contains("policy.json is not valid")
    );
}

#[cfg(not(windows))]
#[test]
fn windows_tools_explain_themselves_elsewhere() {
    let mut server = Server::start();
    for (tool, arguments) in [
        ("windows_powershell_execute", json!({"command": "1"})),
        ("windows_powershell_job", json!({"action": "list"})),
        ("windows_desktop", json!({"action": "windows"})),
        ("chrome_open", json!({})),
    ] {
        let reply = server.call(tool, arguments);
        assert_eq!(reply["error"], "This tool is only available on Windows");
    }
}

#[cfg(windows)]
mod windows {
    use super::*;

    const SHELL: &str = "windows_powershell_execute";

    #[test]
    fn git_does_not_hang_on_server_stdin() {
        let reply = Server::start().call(
            SHELL,
            json!({"command": "git --version", "timeout_ms": 20000}),
        );
        assert!(
            reply["result"]["stdout"]
                .as_str()
                .unwrap()
                .contains("git version"),
            "{reply}"
        );
    }

    #[test]
    fn started_process_cannot_write_into_protocol() {
        let mut server = Server::start();
        let reply = server.call(
            "process_start",
            json!({"program": "cmd.exe", "args": ["/c", "echo LEAK"]}),
        );
        assert!(reply["result"]["pid"].is_u64());
        std::thread::sleep(std::time::Duration::from_secs(1));
        assert_eq!(server.request("ping", json!({}))["result"], json!({}));
    }

    #[test]
    fn folder_rules_hold_against_windows_path_tricks() {
        let root = std::env::temp_dir().join(format!("oa-rules-{}", std::process::id()));
        let secret = root.join("Tajni folder");
        std::fs::create_dir_all(&secret).unwrap();
        std::fs::write(secret.join("a.txt"), "TAJNA").unwrap();
        std::fs::write(root.join("b.txt"), "JAVNO").unwrap();
        let junction = Command::new("cmd.exe")
            .args(["/c", "mklink", "/J"])
            .arg(root.join("veza"))
            .arg(&secret)
            .output()
            .unwrap();
        assert!(junction.status.success());
        let mut server = Server::with_policy(json!({"deny_paths": [secret]}));
        let plain = secret.join("a.txt").to_str().unwrap().to_owned();
        let share = format!("\\\\localhost\\{}$\\{}", &plain[..1], &plain[3..]);
        let short = plain.replace("Tajni folder", "TAJNIF~1");
        for path in [
            plain.clone(),
            plain.to_uppercase(),
            plain.replace('\\', "/"),
            format!("{plain}::$DATA"),
            format!("{plain}."),
            format!("\\\\?\\{plain}"),
            format!("\\\\.\\{plain}"),
            short,
            share,
            root.join("veza\\a.txt").to_str().unwrap().to_owned(),
            root.join("x\\..\\Tajni folder\\a.txt")
                .to_str()
                .unwrap()
                .to_owned(),
        ] {
            let reply = server.call("filesystem_read_file", json!({"path": path}));
            assert!(!reply.to_string().contains("TAJNA"), "{path}: {reply}");
            assert!(reply["error"].is_string(), "{path}");
        }
        let open = server.call("filesystem_read_file", json!({"path": root.join("b.txt")}));
        assert_eq!(open["result"]["content"], "JAVNO");
        let found = server.call(
            "filesystem_search",
            json!({"path": root, "content_regex": "TAJNA|JAVNO"}),
        );
        assert_eq!(found["result"]["count"], 1, "{found}");
        let policy = server.home.join("policy.json");
        for path in [
            policy.to_str().unwrap().to_owned(),
            format!("{}::$DATA", policy.display()),
        ] {
            let reply = server.call(
                "filesystem_write_file",
                json!({"path": path, "content": "{}"}),
            );
            assert!(reply["error"].is_string(), "{path}");
        }
        assert!(
            std::fs::read_to_string(policy)
                .unwrap()
                .contains("deny_paths")
        );
        std::fs::remove_dir(root.join("veza")).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn output_is_utf8() {
        let reply = Server::start().call(SHELL, json!({"command": "'čćžšđ ЉЊ'; cmd /c echo žđ"}));
        let stdout = reply["result"]["stdout"].as_str().unwrap();
        assert!(
            stdout.contains("čćžšđ ЉЊ") && stdout.contains("\nžđ"),
            "{stdout:?}"
        );
    }

    #[test]
    fn timeout_returns_partial_output_and_kills_tree() {
        let mut server = Server::start();
        let marker = format!("-n 9{}", std::process::id());
        let reply = server.call(
            SHELL,
            json!({"command": format!("'POCETAK'; ping {marker} 127.0.0.1"), "timeout_ms": 5000}),
        );
        assert!(reply["error"].as_str().unwrap().contains("timed out"));
        assert!(
            reply["result"]["stdout"]
                .as_str()
                .unwrap()
                .contains("POCETAK")
        );
        let left = server.call(SHELL, json!({"command": format!(
            "@(Get-CimInstance Win32_Process -Filter \"Name='PING.EXE'\" | Where-Object CommandLine -like '*{marker}*').Count"
        )}));
        assert_eq!(left["result"]["stdout"].as_str().unwrap().trim(), "0");
    }

    #[test]
    fn background_job_start_read_finish_and_stop() {
        const JOB: &str = "windows_powershell_job";
        let mut server = Server::start();
        let job = server.call(
            JOB,
            json!({"action": "start", "command": "'A'; Start-Sleep 2; 'B'; exit 3"}),
        );
        let id = job["result"]["job_id"].clone();
        let mut output = String::new();
        let code = loop {
            let reply = server.call(
                JOB,
                json!({"action": "read", "job_id": id, "wait_ms": 20000}),
            );
            output += reply["result"]["stdout"].as_str().unwrap();
            if reply["result"]["running"] == false {
                break reply["result"]["exit_code"].clone();
            }
        };
        assert_eq!(code, 3);
        assert!(output.contains('A') && output.contains('B'));
        let long = server.call(
            JOB,
            json!({"action": "start", "command": "Start-Sleep 600"}),
        );
        let id = long["result"]["job_id"].clone();
        let stopped = server.call(JOB, json!({"action": "stop", "job_id": id}));
        assert_eq!(stopped["result"]["stopped"], true);
        let list = server.call(JOB, json!({"action": "list"}));
        assert_eq!(list["result"]["jobs"], json!([]));
    }
}
