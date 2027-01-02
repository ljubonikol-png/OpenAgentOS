//! MCP server preko stdio. Izlaze sve alate iz openagent-tool-host.
//! Odobravanje poziva radi MCP klijent (npr. Claude Desktop).
use base64::{Engine as _, engine::general_purpose::STANDARD};
use openagent_tool_api::{RiskClass, ToolContext, ToolOutcomeKind};
use openagent_tool_host::ToolRegistry;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

/// Podrzane verzije protokola, najnovija prva.
const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// "filesystem.read_file" -> "Filesystem Read File"
fn title(name: &str) -> String {
    let words = name.split(['.', '_']).map(|word| {
        let (first, rest) = word.split_at(word.len().min(1));
        first.to_uppercase() + rest
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Klijenti ne prihvataju tacke u imenu alata.
fn public_name(name: &str) -> String {
    name.replace('.', "_")
}

async fn handle(
    registry: &ToolRegistry,
    method: &str,
    params: &Value,
) -> Result<Value, (i32, String)> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOLS.into_iter().find(|v| params["protocolVersion"] == *v).unwrap_or(PROTOCOLS[0]),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "openagent", "version": env!("CARGO_PKG_VERSION")}
        })),
        "ping" => Ok(json!({})),
        "tools/list" => {
            let tools: Vec<Value> = registry.descriptors().iter().map(|d| json!({
                "name": public_name(&d.name),
                "description": d.description,
                "inputSchema": d.input_schema,
                "annotations": {
                    "title": title(&d.name),
                    "readOnlyHint": d.risk == RiskClass::ReadOnly,
                    "destructiveHint": matches!(d.risk, RiskClass::Destructive | RiskClass::Privileged)
                }
            })).collect();
            Ok(json!({"tools": tools}))
        }
        "tools/call" => {
            let wanted = params["name"].as_str().unwrap_or_default();
            let tool = registry
                .descriptors()
                .into_iter()
                .find(|d| public_name(&d.name) == wanted)
                .and_then(|d| registry.get(&d.name))
                .ok_or((-32602, format!("Nepoznat alat: {wanted}")))?;
            let input = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let context = ToolContext {
                task_id: "mcp".into(),
                cancellation_requested: false,
                timeout: None,
            };
            let out = tool.execute(input, context).await;
            let ok = matches!(out.kind, ToolOutcomeKind::Succeeded);
            let text = json!({"result": out.output, "error": out.error}).to_string();
            let mut content = vec![json!({"type": "text", "text": text})];
            // Snimak ekrana se salje kao slika, da ga model vidi.
            if wanted == "windows_desktop" && params["arguments"]["action"] == "screenshot" {
                if let Some(path) = out.output["path"].as_str() {
                    if let Ok(bytes) = tokio::fs::read(path).await {
                        content.push(json!({"type": "image", "mimeType": "image/png", "data": STANDARD.encode(bytes)}));
                    }
                }
            }
            Ok(json!({"content": content, "isError": !ok}))
        }
        _ => Err((-32601, format!("Nepoznata metoda: {method}"))),
    }
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let mut registry = ToolRegistry::default();
    #[cfg(windows)]
    openagent_tool_host::register_all_windows_tools(&mut registry).expect("registracija alata");
    #[cfg(not(windows))]
    openagent_tool_host::process_tools::register_process_tools(&mut registry)
        .expect("registracija alata");

    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => stdio(registry).await,
        [flag, port] if flag == "--http" => {
            let port = port
                .parse()
                .map_err(|_| std::io::Error::other("los port"))?;
            http(registry, port).await
        }
        _ => Err(std::io::Error::other(
            "upotreba: openagent-mcp-stdio [--http PORT]",
        )),
    }
}

/// Odgovor na jednu poruku; obavestenja nemaju id i ne dobijaju odgovor.
async fn answer(registry: &ToolRegistry, msg: &Value) -> Option<Value> {
    let (id, method) = (msg.get("id")?, msg["method"].as_str()?);
    Some(match handle(registry, method, &msg["params"]).await {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
        }
    })
}

async fn stdio(registry: ToolRegistry) -> std::io::Result<()> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let writer = tokio::spawn(async move {
        let mut out = tokio::io::stdout();
        while let Some(reply) = rx.recv().await {
            if out
                .write_all(format!("{reply}\n").as_bytes())
                .await
                .is_err()
                || out.flush().await.is_err()
            {
                break;
            }
        }
    });
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let (registry, tx) = (registry.clone(), tx.clone());
        tokio::spawn(async move {
            if let Some(reply) = answer(&registry, &msg).await {
                let _ = tx.send(reply);
            }
        });
    }
    drop(tx);
    writer.await.map_err(std::io::Error::other)
}

/// Streamable HTTP samo na 127.0.0.1, uz obavezan Bearer token.
async fn http(registry: ToolRegistry, port: u16) -> std::io::Result<()> {
    let token = std::env::var("OPENAGENT_MCP_HTTP_TOKEN").unwrap_or_default();
    if token.len() < 32 {
        return Err(std::io::Error::other(
            "OPENAGENT_MCP_HTTP_TOKEN mora imati bar 32 znaka",
        ));
    }
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    eprintln!("MCP na http://127.0.0.1:{port}/mcp");
    loop {
        let (socket, _) = listener.accept().await?;
        let (registry, token) = (registry.clone(), token.clone());
        tokio::spawn(async move {
            let _ = serve(socket, registry, token, port).await;
        });
    }
}

async fn serve(
    socket: tokio::net::TcpStream,
    registry: ToolRegistry,
    token: String,
    port: u16,
) -> std::io::Result<()> {
    let (read, mut write) = socket.into_split();
    let mut reader = BufReader::new(read);
    let mut head = Vec::new();
    {
        let mut limited = (&mut reader).take(16 * 1024);
        loop {
            let mut line = String::new();
            if limited.read_line(&mut line).await? == 0 {
                return Ok(());
            }
            if line.trim_end().is_empty() {
                break;
            }
            head.push(line.trim_end().to_string());
        }
    }
    let header = |name: &str| {
        head.iter().skip(1).find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
        })
    };
    let request = head.first().cloned().unwrap_or_default();
    let host = header("host").unwrap_or_default();
    let length: usize = header("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    // Origin salju samo pregledaci, pa se odbija.
    let (status, body) = if header("origin").is_some()
        || (host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}"))
    {
        ("403 Forbidden", String::new())
    } else if header("authorization") != Some(format!("Bearer {token}")) {
        ("401 Unauthorized", String::new())
    } else if !request.starts_with("POST /mcp ") {
        ("405 Method Not Allowed", String::new())
    } else if length == 0 || length > 4 * 1024 * 1024 {
        ("400 Bad Request", String::new())
    } else {
        let mut data = vec![0; length];
        reader.read_exact(&mut data).await?;
        match serde_json::from_slice::<Value>(&data) {
            Ok(msg) => match answer(&registry, &msg).await {
                Some(reply) => ("200 OK", reply.to_string()),
                None => ("202 Accepted", String::new()),
            },
            Err(_) => ("400 Bad Request", String::new()),
        }
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    write.write_all(response.as_bytes()).await?;
    write.shutdown().await
}
