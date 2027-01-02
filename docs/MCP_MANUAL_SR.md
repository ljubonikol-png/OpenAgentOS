# DeskRuka 0.4.0 - Korisničko uputstvo

## 1. Šta je
Lokalni MCP server za Windows. AI klijentu omogućava da pokreće PowerShell, čita, piše, menja, pretražuje i lista fajlove, pokreće poslove u pozadini, upravlja procesima, prozorima, mišem, tastaturom i clipboardom, pravi snimke ekrana i otvara Chrome.

## 2. Zahtevi
Windows 10 ili 11 (64-bit), Windows PowerShell 5.1 i MCP klijent. Google Chrome je potreban samo za chrome_open.

## 3. Instalacija
1. Pokreni `DeskRuka-Setup-0.4.0.exe`. Administratorska prava nisu potrebna. Fajl nije digitalno potpisan, pa SmartScreen može da upozori.
2. Fajlovi idu u `%LOCALAPPDATA%\Programs\DeskRuka`.
3. Ako postoje podešavanja za Claude Desktop, instaler pita da li da doda server. Stara podešavanja čuva kao rezervnu kopiju.
4. Potpuno ugasi AI klijenta i pokreni ga ponovo.

Za Codex (CLI, IDE i aplikaciju) pokreni `DeskRuka-Codex-Setup-0.4.0.exe`. On sam upisuje server u `%USERPROFILE%\.codex\config.toml` (ili `%CODEX_HOME%`) i čuva rezervnu kopiju.

Opcije: `/quiet`, `/noconfig`, `/dir=C:\putanja`, `/uninstall`.

Sa OpenAgent MCP 0.3.0 ili starijeg prelaziš tako što pokreneš DeskRuka instaler. On preuzima postojeći upis u Claude Desktop i Codex i tvoj `policy.json`. Zatim deinstaliraj OpenAgent MCP u Windows Settings > Apps. Ostalim klijentima upiši novu putanju.

## 4. Povezivanje klijenata
Umesto `USER` upiši svoje Windows korisničko ime. U JSON-u se obrnute kose crte pišu duplo.

Claude Desktop, Cursor, Cline (format mcpServers):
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

### Lokalni HTTP
Pokreni u PowerShellu i ostavi prozor otvoren:
```
powershell -ExecutionPolicy Bypass -File "$env:LOCALAPPDATA\Programs\DeskRuka\pokreni-http.ps1"
```
URL je `http://127.0.0.1:8765/mcp`, a zaglavlje `Authorization: Bearer TOKEN`. Token je u `%LOCALAPPDATA%\DeskRuka\mcp-token.txt`. Server odgovara na POST zahteve JSON-om (bez SSE toka). AI aplikacije u pregledaču ne mogu da pristupe adresi 127.0.0.1.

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
- Alati za čitanje, izmenu i pisanje fajlova rade samo sa UTF-8 tekstom. Za binarne fajlove, brisanje i premeštanje koristi se PowerShell.
- PowerShell komanda se prekida posle 120 sekundi ako se ne zada `timeout_ms`. Gase se i svi procesi koje je pokrenula, a izlaz do prekida se vraća. Za duge poslove koristi `windows_powershell_job`.
- Komande ne mogu da čitaju unos sa tastature (stdin je prazan), a `process_start` ne vraća izlaz programa.

## 7. Bezbednost
### Pravila
Napravi `%LOCALAPPDATA%\DeskRuka\policy.json`. Nijedno polje nije obavezno:

```json
{
  "deny_paths": ["C:\\Users\\USER\\Documents\\Private"],
  "deny_tools": ["process_terminate"],
  "read_only": false,
  "audit_log": true
}
```

| Polje | Dejstvo |
|---|---|
| `deny_paths` | Alati za fajlove ne mogu da otvore ove foldere, ni preko linkova ili drugačije napisane putanje |
| `allow_paths` | Alati za fajlove mogu da otvore samo ove foldere |
| `deny_tools` | Navedeni alati su sakriveni i blokirani |
| `read_only` | Ostaju samo alati koji ništa ne menjaju |
| `audit_log` | `false` isključuje zapis |

- Pravila se čitaju kad se server pokrene. Posle izmene ponovo pokreni AI klijenta.
- Proveri ih komandom `deskruka.exe --check-policy`. Ako fajl ima grešku, server blokira svaki poziv.
- **Pravila za foldere ograničavaju samo alate za fajlove.** PowerShell, pokrenuti programi i desktop i dalje mogu do svakog fajla tvog naloga, uključujući `policy.json`. Da folder zaista zatvoriš, u `deny_tools` dodaj i `windows_powershell_execute`, `windows_powershell_job`, `process_start` i `windows_desktop`, ili uključi `read_only`.
- Uz `deny_paths`, mrežni folderi su blokirani ako nisu navedeni u `allow_paths`.

### Zapis
Svaki poziv se upisuje u `%LOCALAPPDATA%\DeskRuka\audit-GGGG-MM.jsonl`: vreme (UTC), alat, argumenti, ishod i trajanje. Umesto sadržaja fajlova i otkucanog teksta upisuje se samo dužina. PowerShell komande se upisuju cele, pa i lozinke u njima završavaju u zapisu. Zapis ostaje na tvom računaru i ne briše se sam. Claude iz Microsoft Store-a može držati ovaj folder pod `%LOCALAPPDATA%\Packages`.

### Odobravanje
Pravila ne zamenjuju odobravanje. Odobravanje radi tvoj AI klijent. Ostavi odobravanje uključeno za PowerShell, pisanje fajlova, desktop i procese. Web stranica ili dokument mogu sadržati uputstva kojima neko pokušava da prevari AI. Token nikome ne šalji. Snimci ekrana ostaju u `%LOCALAPPDATA%\DeskRuka\screenshots`; povremeno ih obriši.

## 8. Rešavanje problema
- Alati se ne pojavljuju: potpuno ugasi klijenta (i iz sistemske trake) i proveri putanju u podešavanjima. Claude iz Microsoft Store-a može čuvati podešavanja na drugom mestu: Settings > Developer > Edit Config.
- HTTP 401: token je pogrešan ili ga nema. 403: zahtev dolazi iz pregledača ili koristi drugo ime hosta.
- Klik promašuje: napravi nov snimak i proveri `left`/`top`.
- Klik ne radi u administratorskom prozoru: pokreni klijenta kao administrator.

## 9. Deinstalacija
Windows Settings > Apps > DeskRuka, ili pokreni instaler sa `/uninstall`. Token i snimci ostaju u `%LOCALAPPDATA%\DeskRuka`.

## 10. Referenca alata (opisi su na engleskom, kako ih vidi AI)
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
