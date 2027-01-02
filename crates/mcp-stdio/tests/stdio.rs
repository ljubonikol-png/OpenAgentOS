//! Prava serverska binarka preko stdin/stdout, kako je pokrecu klijenti.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Server {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_openagent-mcp-stdio"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (stdin, stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        Self {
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
    #[cfg(windows)]
    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let reply = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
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
    assert!(!tools.is_empty());
    for tool in tools {
        assert!(!tool["annotations"]["title"].as_str().unwrap().is_empty());
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert!(!tool["name"].as_str().unwrap().contains('.'));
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
