# OpenAgent MCP 0.1.0 - Korisničko uputstvo

## 1. Šta je
Lokalni MCP server za Windows. AI klijentu omogućava da pokreće PowerShell, čita, piše i lista fajlove, upravlja procesima, prozorima, mišem, tastaturom i clipboardom, pravi snimke ekrana i otvara Chrome.

## 2. Zahtevi
Windows 10 ili 11 (64-bit), Windows PowerShell 5.1 i MCP klijent. Google Chrome je potreban samo za chrome_open.

## 3. Instalacija
1. Pokreni `OpenAgentMCP-Setup-0.1.0.exe`. Administratorska prava nisu potrebna. Fajl nije digitalno potpisan, pa SmartScreen može da upozori.
2. Fajlovi idu u `%LOCALAPPDATA%\Programs\OpenAgentMCP`.
3. Ako postoje podešavanja za Claude Desktop, instaler pita da li da doda server. Stara podešavanja čuva kao rezervnu kopiju.
4. Potpuno ugasi AI klijenta i pokreni ga ponovo.

Opcije: `/quiet`, `/noconfig`, `/dir=C:\putanja`, `/uninstall`.

## 4. Povezivanje klijenata
Umesto `USER` upiši svoje Windows korisničko ime. U JSON-u se obrnute kose crte pišu duplo.

Claude Desktop, Cursor, Cline (format mcpServers):
```json
{ "mcpServers": { "openagent": { "command": "C:\\Users\\USER\\AppData\\Local\\Programs\\OpenAgentMCP\\openagent-mcp.exe" } } }
```
VS Code (`.vscode\mcp.json`):
```json
{ "servers": { "openagent": { "type": "stdio", "command": "C:\\Users\\USER\\AppData\\Local\\Programs\\OpenAgentMCP\\openagent-mcp.exe" } } }
```
Codex CLI (`config.toml`):
```toml
[mcp_servers.openagent]
command = 'C:\Users\USER\AppData\Local\Programs\OpenAgentMCP\openagent-mcp.exe'
```

### Lokalni HTTP
Pokreni u PowerShellu i ostavi prozor otvoren:
```
powershell -ExecutionPolicy Bypass -File "$env:LOCALAPPDATA\Programs\OpenAgentMCP\pokreni-http.ps1"
```
URL je `http://127.0.0.1:8765/mcp`, a zaglavlje `Authorization: Bearer TOKEN`. Token je u `%LOCALAPPDATA%\OpenAgentOS\mcp-token.txt`. Server odgovara na POST zahteve JSON-om (bez SSE toka). AI aplikacije u pregledaču ne mogu da pristupe adresi 127.0.0.1.

## 5. Svakodnevna upotreba
Piši običnim jezikom, na primer:
- "Izlistaj fajlove u D:\Projekti."
- "Pokreni testove i popravi prvu grešku."
- "Napravi snimak ekrana i reci šta je otvoreno."
- "Otvori Notepad i otkucaj spisak za kupovinu."

Za rad na ekranu AI treba da: izlista prozore, fokusira jedan, pročita njegove elemente ili napravi snimak, uradi radnju i novim snimkom proveri rezultat.

Miš: move, left, right, middle, double, down, up, scroll. Prevlačenje = down na početku, up na kraju. Pikseli snimka odgovaraju koordinatama miša kada su `left` i `top` jednaki 0; ako imaš monitor levo ili iznad glavnog, dodaj `left`/`top`.

Tasteri (SendKeys sintaksa): `^` Ctrl, `%` Alt, `+` Shift, `{ENTER}`, `{TAB}`, `{ESC}`. Primer `^s`. Windows taster nije podržan. Za duži tekst i naša slova upiši tekst u clipboard pa pošalji `^v`.

## 6. Ograničenja
- AI ima prava tvog Windows naloga. Za administratorske poslove pokreni AI klijenta sa "Run as administrator".
- Ne može da potvrdi UAC prozor niti da upravlja zaključanim ekranom.
- Alati za čitanje i pisanje fajlova rade samo sa UTF-8 tekstom. Za binarne fajlove, brisanje, premeštanje i pretragu koristi se PowerShell.
- PowerShell komanda se prekida posle 120 sekundi ako se ne zada `timeout_ms`.

## 7. Bezbednost
Server ne primenjuje OpenAgentOS policy engine. Odobravanje radi tvoj AI klijent. Ostavi odobravanje uključeno za PowerShell, pisanje fajlova, desktop i procese. Web stranica ili dokument mogu sadržati uputstva kojima neko pokušava da prevari AI. Token nikome ne šalji. Snimci ekrana ostaju u `%LOCALAPPDATA%\OpenAgentOS\screenshots`; povremeno ih obriši.

## 8. Rešavanje problema
- Alati se ne pojavljuju: potpuno ugasi klijenta (i iz sistemske trake) i proveri putanju u podešavanjima. Claude iz Microsoft Store-a može čuvati podešavanja na drugom mestu: Settings > Developer > Edit Config.
- HTTP 401: token je pogrešan ili ga nema. 403: zahtev dolazi iz pregledača ili koristi drugo ime hosta.
- Klik promašuje: napravi nov snimak i proveri `left`/`top`.
- Klik ne radi u administratorskom prozoru: pokreni klijenta kao administrator.

## 9. Deinstalacija
Windows Settings > Apps > OpenAgent MCP, ili pokreni instaler sa `/uninstall`. Token i snimci ostaju u `%LOCALAPPDATA%\OpenAgentOS`.

## 10. Referenca alata (opisi su na engleskom, kako ih vidi AI)
### chrome_open

Open Google Chrome, optionally at an HTTP or HTTPS URL. Use windows.desktop to inspect Chrome windows and interact with their accessible controls.

```json
{"properties":{"url":{"type":"string"}},"type":"object"}
```

### filesystem_list_directory

List files and directories at a local path, including names, types, and sizes.

```json
{"additionalProperties":false,"properties":{"path":{"type":"string"}},"required":["path"],"type":"object"}
```

### filesystem_read_file

Read a UTF-8 text file from the local computer. Binary files should use a dedicated inspection tool.

```json
{"additionalProperties":false,"properties":{"path":{"type":"string"}},"required":["path"],"type":"object"}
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
