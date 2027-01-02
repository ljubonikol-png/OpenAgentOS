# DeskRuka

[![DeskRuka on Glama](https://glama.ai/mcp/servers/ljubonikol-png/DeskRuka/badges/score.svg)](https://glama.ai/mcp/servers/ljubonikol-png/DeskRuka) [![Listed on mcpservers.org](https://mcpservers.org/badge.svg)](https://mcpservers.org/servers/ljubonikol-png/deskruka)

Local MCP server that lets Claude Desktop, Codex, Cursor, VS Code and other MCP clients work on a Windows PC: PowerShell, background jobs, files, search, processes, windows, mouse, keyboard and screenshots.

One native executable written in Rust. No Python or Node.js needed. "Ruka" is Serbian for "hand". Formerly OpenAgent MCP.

## Download

| Client | Installer |
|---|---|
| Claude Desktop | [DeskRuka-Setup-0.4.2.exe](https://github.com/ljubonikol-png/DeskRuka/releases/download/v0.4.2/DeskRuka-Setup-0.4.2.exe) |
| Codex | [DeskRuka-Codex-Setup-0.4.2.exe](https://github.com/ljubonikol-png/DeskRuka/releases/download/v0.4.2/DeskRuka-Codex-Setup-0.4.2.exe) |

Checksums: [SHA256SUMS.txt](https://github.com/ljubonikol-png/DeskRuka/releases/download/v0.4.2/SHA256SUMS.txt)

MCP Registry: `io.github.ljubonikol-png/deskruka` · [MCPB package](https://github.com/ljubonikol-png/DeskRuka/releases/download/v0.4.2/DeskRuka-0.4.2-win-x64.mcpb)

Manuals: [English](docs/MCP_MANUAL_EN.md) · [Srpski](docs/MCP_MANUAL_SR.md)

## Install

1. Run the installer. Administrator rights are not needed. It is not code-signed yet, so Windows SmartScreen may warn you.
2. The Claude Desktop installer asks before it adds the server. The Codex installer adds it to `config.toml`. Both keep a backup of the file they change.
3. Quit the AI client completely and start it again.

Requires 64-bit Windows 10 or 11. On other systems the server starts and lists its tools, which directories use for inspection, but the PowerShell, process list, desktop and Chrome tools only return an error there.

For other clients, install with either file and add:

```json
{ "mcpServers": { "deskruka": { "command": "C:\\Users\\USER\\AppData\\Local\\Programs\\DeskRuka\\deskruka.exe" } } }
```

## Tools

| Tool | What it does |
|---|---|
| `windows_powershell_execute` | Runs a command and returns its output and exit code |
| `windows_powershell_job` | Runs dev servers and builds in the background |
| `filesystem_read_file` | Reads a text file, or a range of its lines |
| `filesystem_write_file` | Creates or overwrites a text file |
| `filesystem_edit_file` | Replaces an exact piece of text in a file |
| `filesystem_list_directory` | Lists a folder |
| `filesystem_search` | Finds files by name or content and respects `.gitignore` |
| `process_list` | Lists running processes |
| `process_start` | Starts a program |
| `process_terminate` | Stops a process and its children |
| `windows_desktop` | Windows, UI elements, mouse, keyboard, clipboard and screenshots |
| `chrome_open` | Opens Google Chrome, optionally at a URL |

The server uses stdio. It can also listen on `127.0.0.1` over HTTP with a bearer token; see the manual.

## Security

- The server acts with the rights of your Windows account.
- You can block folders and tools, or allow only reading, in `policy.json`. Folder rules limit the file tools; PowerShell, started programs and the desktop must be blocked separately. See [Security in the manual](docs/MCP_MANUAL_EN.md#7-security).
- Each call is written to a local log that you can turn off.
- Approval is done by your AI client. Keep it on for PowerShell, file writes, processes and the desktop.
- Web pages and documents can contain text meant to trick the AI. Check what it is about to do.
- No independent security review has been done yet.
- To report a vulnerability, see [SECURITY.md](SECURITY.md). Components are listed in the [SBOM](sbom/deskruka-0.4.2.cdx.json).

## Code signing policy

Releases are not code-signed yet. The project is preparing an application to SignPath Foundation. See the [code signing policy](CODE_SIGNING_POLICY.md).

## Privacy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. Tool results go to the AI client you connect, and that client's privacy policy applies to them.

## Build from source

Needs Rust and Windows.

```powershell
cargo test --workspace
New-Item -ItemType Directory -Force dist
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

The installers are written to `dist`.

## OpenAgent OS

This repository also contains OpenAgent OS, a model-independent agent for Windows that is still in development. Its desktop app is currently an MCP console; the agent runtime and model providers are not connected to it yet. See the [roadmap](docs/ROADMAP.md) and [architecture](docs/ARCHITECTURE.md).

## License

[MIT](LICENSE). Third-party libraries keep their own licenses: [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
