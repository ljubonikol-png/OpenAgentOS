# DeskRuka 0.4.0 - User Manual

## 1. What it is
A local MCP server for Windows. It lets an AI client run PowerShell, read, edit, search, write and list files, run background jobs, manage processes, control windows, mouse, keyboard, clipboard, take screenshots and open Chrome.

## 2. Requirements
Windows 10 or 11 (64-bit), Windows PowerShell 5.1, an MCP client. Google Chrome only for chrome_open.

## 3. Installation
1. Run `DeskRuka-Setup-0.4.0.exe`. Administrator rights are not needed. The file is not code-signed, so SmartScreen may warn you.
2. The files go to `%LOCALAPPDATA%\Programs\DeskRuka`.
3. If Claude Desktop settings exist, you are asked whether to add the server. A backup of the settings is kept.
4. Fully quit the AI client and start it again.

For Codex (CLI, IDE and app) run `DeskRuka-Codex-Setup-0.4.0.exe`. It registers the server in `%USERPROFILE%\.codex\config.toml` (or `%CODEX_HOME%`) and keeps a backup.

Options: `/quiet`, `/noconfig`, `/dir=C:\path`, `/uninstall`.

To move from OpenAgent MCP 0.3.0 or older, run the DeskRuka setup. It takes over the existing Claude Desktop and Codex entries together with your `policy.json`. Then uninstall OpenAgent MCP in Windows Settings > Apps. Other clients need the new path.

## 4. Connecting clients
Replace `USER` with your Windows user name. Backslashes are doubled in JSON.

Claude Desktop, Cursor, Cline (mcpServers format):
```json
{ "mcpServers": { "deskruka": { "command": "C:\\Users\\USER\\AppData\\Local\\Programs\\DeskRuka\\deskruka.exe" } } }
```
VS Code (`.vscode\mcp.json`):
```json
{ "servers": { "deskruka": { "type": "stdio", "command": "C:\\Users\\USER\\AppData\\Local\\Programs\\DeskRuka\\deskruka.exe" } } }
```
Codex CLI (`config.toml`):
```toml
[mcp_servers.deskruka]
command = 'C:\Users\USER\AppData\Local\Programs\DeskRuka\deskruka.exe'
```

### Local HTTP
Run in PowerShell and keep the window open:
```
powershell -ExecutionPolicy Bypass -File "$env:LOCALAPPDATA\Programs\DeskRuka\pokreni-http.ps1"
```
URL `http://127.0.0.1:8765/mcp`, header `Authorization: Bearer TOKEN`. The token is in `%LOCALAPPDATA%\DeskRuka\mcp-token.txt`. The server answers POST requests with JSON (no SSE stream). Web-based AI apps cannot reach 127.0.0.1.

## 5. Everyday use
Just ask in plain language, for example:
- "List the files in D:\Projects."
- "Run the tests and fix the first error."
- "Take a screenshot and tell me what is open."
- "Open Notepad and type a shopping list."

For screen work the AI should: list windows, focus one, read its element tree or take a screenshot, act, then take another screenshot to check.

Mouse: move, left, right, middle, double, down, up, scroll. Drag = down at the start, up at the end. Screenshot pixels match mouse coordinates when `left` and `top` are 0; with monitors left of or above the main one, add `left`/`top`.

Keys (SendKeys syntax): `^` Ctrl, `%` Alt, `+` Shift, `{ENTER}`, `{TAB}`, `{ESC}`. Example `^s`. The Windows key is not supported. For long text or special characters write to the clipboard and send `^v`.

## 6. Limits
- The AI has the rights of your Windows account. For administrator tasks, start the AI client with "Run as administrator".
- It cannot answer UAC prompts or control the lock screen.
- File read, edit and write tools handle UTF-8 text only. Use PowerShell for binary files, delete and move.
- PowerShell commands stop after 120 seconds unless `timeout_ms` is given. Every process they started is stopped too, and the output so far is returned. Use `windows_powershell_job` for long work.
- Commands cannot read keyboard input (stdin is empty), and `process_start` does not return program output.

## 7. Security
### Rules
Create `%LOCALAPPDATA%\DeskRuka\policy.json`. Every field is optional:

```json
{
  "deny_paths": ["C:\\Users\\USER\\Documents\\Private"],
  "deny_tools": ["process_terminate"],
  "read_only": false,
  "audit_log": true
}
```

| Field | Effect |
|---|---|
| `deny_paths` | File tools cannot open these folders, also through links or other spellings of the path |
| `allow_paths` | File tools can open only these folders |
| `deny_tools` | The listed tools are hidden and blocked |
| `read_only` | Only tools that change nothing stay available |
| `audit_log` | `false` turns the log off |

- Rules are read when the server starts. Restart the AI client after a change.
- Check them with `deskruka.exe --check-policy`. If the file has an error, the server blocks every call.
- **Folder rules limit file tools only.** PowerShell, started programs and the desktop can still reach every file of your account, including `policy.json`. To really close a folder, also add `windows_powershell_execute`, `windows_powershell_job`, `process_start` and `windows_desktop` to `deny_tools`, or set `read_only`.
- With `deny_paths`, network folders are blocked unless they are listed in `allow_paths`.

### Log
Each call is written to `%LOCALAPPDATA%\DeskRuka\audit-YYYY-MM.jsonl`: time (UTC), tool, arguments, outcome and duration. File contents and typed text are replaced by their length. PowerShell commands are written out, so passwords inside them end up in the log. The log stays on your computer and is not deleted automatically. Claude from the Microsoft Store may keep this folder under `%LOCALAPPDATA%\Packages`.

### Approval
The rules do not replace approval. Approval is done by your AI client. Keep approval on for PowerShell, file writes, desktop and process tools. A web page or document can contain instructions meant to trick the AI. Never share the token. Screenshots are kept in `%LOCALAPPDATA%\DeskRuka\screenshots`; delete them from time to time.

## 8. Troubleshooting
- Tools do not appear: quit the client completely (also from the tray) and check the path in its settings. The Microsoft Store version of Claude may keep settings elsewhere: use Settings > Developer > Edit Config.
- HTTP 401: wrong or missing token. 403: the request came from a browser or used another host name.
- Clicks miss: take a new screenshot and check `left`/`top`.
- A click does nothing in an admin window: run the client as administrator.

## 9. Uninstall
Windows Settings > Apps > DeskRuka, or run the setup file with `/uninstall`. The token and screenshots stay in `%LOCALAPPDATA%\DeskRuka`.

## 10. Tool reference
### chrome_open

Open Google Chrome, optionally at an HTTP or HTTPS URL. Use windows.desktop to inspect Chrome windows and interact with their accessible controls.

```json
{"properties":{"url":{"type":"string"}},"type":"object"}
```

### filesystem_edit_file

Replace an exact piece of text in a UTF-8 file without rewriting the rest. old_text must occur exactly once unless replace_all is true. Windows line endings are preserved.

```json
{"additionalProperties":false,"properties":{"new_text":{"type":"string"},"old_text":{"type":"string"},"path":{"type":"string"},"replace_all":{"type":"boolean"}},"required":["path","old_text","new_text"],"type":"object"}
```

### filesystem_list_directory

List files and directories at a local path, including names, types, and sizes.

```json
{"additionalProperties":false,"properties":{"path":{"type":"string"}},"required":["path"],"type":"object"}
```

### filesystem_read_file

Read a UTF-8 text file from the local computer. For large files use offset (first line, from 1) and limit (number of lines). Binary files should use a dedicated inspection tool.

```json
{"additionalProperties":false,"properties":{"limit":{"minimum":1,"type":"integer"},"offset":{"minimum":1,"type":"integer"},"path":{"type":"string"}},"required":["path"],"type":"object"}
```

### filesystem_search

Search a directory tree by file name (name_glob, e.g. *.rs or src/**/*.ts) and/or by line content (content_regex). Hidden files and files excluded by .gitignore are skipped unless include_ignored is true. Binary files and files over 10 MB are not searched by content; skipped counts them.

```json
{"additionalProperties":false,"properties":{"content_regex":{"type":"string"},"ignore_case":{"description":"Applies to content_regex","type":"boolean"},"include_ignored":{"type":"boolean"},"max_results":{"maximum":5000,"minimum":1,"type":"integer"},"name_glob":{"type":"string"},"path":{"type":"string"}},"required":["path"],"type":"object"}
```

### filesystem_write_file

Create or overwrite a UTF-8 text file at the requested path. Parent directories must already exist.

```json
{"additionalProperties":false,"properties":{"content":{"type":"string"},"path":{"type":"string"}},"required":["path","content"],"type":"object"}
```

### process_list

Enumerate running Windows processes, returning process ID, name, and executable path when available.

```json
{"additionalProperties":false,"properties":{"limit":{"maximum":2000,"minimum":1,"type":"integer"},"name_filter":{"type":"string"}},"type":"object"}
```

### process_start

Start an executable directly without invoking a shell. Arguments are passed as separate argv values.

```json
{"additionalProperties":false,"properties":{"args":{"items":{"type":"string"},"type":"array"},"program":{"type":"string"},"working_directory":{"type":"string"}},"required":["program"],"type":"object"}
```

### process_terminate

Terminate a Windows process tree by PID. This is a destructive process action and requires user policy approval.

```json
{"additionalProperties":false,"properties":{"pid":{"minimum":1,"type":"integer"}},"required":["pid"],"type":"object"}
```

### windows_desktop

Inspect and interact with Windows UI Automation elements, windows, mouse, keyboard, clipboard and screenshots. Element indices are from the latest tree and may change. mouse operation: move, left, right, middle, double, down, up (drag = down then up), scroll (value = delta, 120 per notch). keys uses .NET SendKeys syntax (^s, %{F4}, {ENTER}). element operation: focus, invoke, set_value. window operation: focus, close, minimize, maximize, restore.

```json
{"properties":{"action":{"enum":["windows","tree","element","window","mouse","keys","clipboard_read","clipboard_write","screenshot"],"type":"string"},"hwnd":{"type":"integer"},"index":{"type":"integer"},"keys":{"type":"string"},"limit":{"type":"integer"},"offset":{"type":"integer"},"operation":{"type":"string"},"text":{"type":"string"},"value":{"type":"string"},"x":{"type":"integer"},"y":{"type":"integer"}},"required":["action"],"type":"object"}
```

### windows_powershell_execute

Execute a PowerShell command on the user's Windows computer and return stdout, stderr, and exit code. The command runs with the current user's Windows permissions.

```json
{"additionalProperties":false,"properties":{"command":{"description":"PowerShell source code to execute","type":"string"},"timeout_ms":{"maximum":86400000,"minimum":100,"type":"integer"},"working_directory":{"description":"Optional existing working directory","type":"string"}},"required":["command"],"type":"object"}
```

### windows_powershell_job

Run a long PowerShell command in the background (dev servers, builds, watchers). start returns job_id. read returns output produced since the last read and waits up to wait_ms for new output; once a job has finished, read returns its exit_code and forgets it. stop kills the whole process tree. Jobs end when this server exits. At most the latest 1 MB of unread output per stream is kept.

```json
{"additionalProperties":false,"properties":{"action":{"enum":["start","read","stop","list"],"type":"string"},"command":{"description":"PowerShell source code, for start","type":"string"},"job_id":{"minimum":1,"type":"integer"},"wait_ms":{"maximum":50000,"minimum":0,"type":"integer"},"working_directory":{"type":"string"}},"required":["action"],"type":"object"}
```
