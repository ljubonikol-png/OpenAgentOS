# OpenAgent OS — korisničko uputstvo

## 1. Namena i trenutno stanje

OpenAgent OS je Windows desktop MCP konzola i MCP server. Konzola otkriva alate i poziva ih preko stdio ili Streamable HTTP transporta. Za rad konzole nije potreban AI provider, API ključ za model niti cloud model.

Ugrađeni server trenutno oglašava dva alata.

| Alat | Rezultat |
| --- | --- |
| `openagent_version` | Verzija MCP servera |
| `task_status_counts` | Zbirni broj zadataka po statusu iz lokalne istorije |

Server ne oglašava proizvoljne Windows alate. Desktop konzola može da radi i sa drugim MCP serverima koji podržavaju korišćeni protokol. Server nudi MCP resources i prompts. Sampling i elicitation nisu implementirani. Dijalog za odobrenje svakog pojedinačnog poziva nije implementiran u desktop konzoli. Ponašanje potvrde u spoljnim klijentima zavisi od samog klijenta.

## 2. Pokretanje

Pokrenite `openagent-desktop.exe` iz release direktorijuma ili instalirajte NSIS paket.

- EXE: `D:\OpenAgentOS\apps\desktop\src-tauri\target\release\openagent-desktop.exe`
- Installer: `D:\OpenAgentOS\apps\desktop\src-tauri\target\release\bundle\nsis\OpenAgent OS_0.1.0_x64-setup.exe`
- Ugrađeni server: `openagent-mcp.exe` pored desktop EXE-a u instalaciji.

Ako je druga instanca otvorena, koristite postojeći prozor ili ga zatvorite pre pokretanja nove verzije.

## 3. Rad u desktop konzoli

### Ugrađeni server

1. Izaberite **Use bundled server**.
2. Izaberite **Discover tools**.
3. U polju **Tool** izaberite `openagent_version`.
4. Pregledajte prikazanu šemu. Za ovaj alat argumenti su `{}`.
5. Izaberite **Call tool**. Rezultat se prikazuje ispod dugmeta.

Za `task_status_counts` takođe koristite `{}`. Rezultat je zbir po statusima. Ako istorija ne postoji, server vraća nulte brojeve.

### Drugi stdio server

1. Izaberite transport **stdio**.
2. Unesite punu putanju do izvršnog fajla.
3. Unesite argumente kao JSON niz stringova, na primer `[]`.
4. Pokrenite discovery i izaberite oglašeni alat.
5. Unesite JSON objekat argumenata prema prikazanoj `inputSchema` i pozovite alat.

Konzola pokreće stdio server za discovery i ponovo za pojedinačni poziv. Serveri koji zahtevaju trajnu sesiju između poziva mogu imati ograničenu funkcionalnost.

### Streamable HTTP

1. Pokrenite HTTP MCP server. Za ugrađeni server iz direktorijuma projekta koristite:

```powershell
cargo run -p openagent-mcp -- --http 3000
```

2. Izaberite **Streamable HTTP** i unesite `http://127.0.0.1:3000/mcp`.
3. Pokrenite discovery, izaberite alat i unesite argumente.
4. Zatvorite terminal servera kada završite test.

Ugrađeni HTTP režim sluša samo na lokalnoj adresi. Drugi uređaj ili cloud klijent ne može direktno koristiti ovu adresu.

### Profili i rezultati

Unesite naziv profila i izaberite **Save profile**. Profili za oba transporta ostaju sačuvani lokalno. Izbor sačuvanog profila popunjava polja veze.

Rezultati su vidljivi u trenutnoj sesiji. Za trajno čuvanje označite **Save result locally** pre poziva. Dugme **Refresh saved results** učitava sačuvane rezultate. Čuvanje je opciono i može uključiti podatke koje je vratio pozvani alat.

Podaci se nalaze u `%LOCALAPPDATA%\OpenAgentOS`. HTTP profili koriste direktorijum `mcp-profiles`, stdio profili `mcp-stdio-profiles`, a rezultati datoteku `mcp-console-history.jsonl`. Postojeće datoteke se ne brišu pri običnom pokretanju.

### MCP prompts i resources

Posle uspešnog discovery-ja izaberite **List prompts and resources**. Lista prikazuje dostupne šablone i URI resursa. Izaberite stavku i zatim **Read selected item**. Za promptove koji imaju argumente unesite JSON objekat prema njihovoj definiciji.

Ugrađeni server nudi promptove `server_overview` i `task_summary`. Resursi su `openagent://server/info` i `openagent://tasks/summary`. MCP promptovi predstavljaju šablone razgovora. Oni ne služe za odobravanje pristupa.

## 4. MCP klijenti

Primeri su šabloni za konfiguraciju. Prilagodite putanju do stvarno instaliranog EXE-a. Konfiguraciju dodajte postojećem dokumentu klijenta, bez prepisivanja drugih servera. Primeri nisu potvrda da je konkretan nalog povezan.

### Codex CLI / IDE

Lokalni stdio server može se navesti u `~/.codex/config.toml`:

```toml
[mcp_servers.openagent]
command = 'D:\OpenAgentOS\apps\desktop\src-tauri\target\release\openagent-mcp.exe'
args = []
```

Proverite da li se pojavljuje u `codex mcp list`. U sesiji zatražite poziv `openagent_version` i proverite vraćenu verziju. Za HTTP režim konfiguracija može koristiti polje `url` umesto `command` i `args`.

### VS Code / GitHub Copilot

Za editor format u `.vscode/mcp.json`:

```json
{
  "servers": {
    "openagent": {
      "type": "stdio",
      "command": "D:\\OpenAgentOS\\apps\\desktop\\src-tauri\\target\\release\\openagent-mcp.exe",
      "args": []
    }
  }
}
```

Za lokalni HTTP server koristite sledeći unos u objektu `servers`:

```json
{
  "servers": {
    "openagent": {
      "type": "http",
      "url": "http://127.0.0.1:3000/mcp"
    }
  }
}
```

U Command Palette otvorite MCP listu servera i proverite da li se prikazuju dva alata. U Copilot agent sesiji izaberite server i zatražite verziju. Noviji Copilot režimi mogu koristiti poseban portable format opisan u zvaničnoj dokumentaciji.

### Claude Desktop

Lokalni MCP server se u podržanim verzijama dodaje kroz lokalnu MCP konfiguraciju ili Extensions interfejs. Primer klasičnog `mcpServers` formata:

```json
{
  "mcpServers": {
    "openagent": {
      "command": "D:\\OpenAgentOS\\apps\\desktop\\src-tauri\\target\\release\\openagent-mcp.exe",
      "args": []
    }
  }
}
```

Posle izmene ponovo pokrenite Claude Desktop. U prikazu lokalnih MCP servera proverite status i listu alata. Lokalni Desktop server i udaljeni connector su različiti načini povezivanja.

### ChatGPT

ChatGPT cloud ne može pristupiti lokalnom `127.0.0.1` serveru. Za stvarno povezivanje potreban je podržani udaljeni MCP endpoint ili Secure MCP Tunnel, kao i nalog sa pristupom dodavanju prilagođenog MCP servera. Trenutni ugrađeni HTTP režim je lokalni i nije samostalno javno hostovan servis.

U ChatGPT Plugins interfejsu izaberite dodavanje prilagođenog MCP servera, unesite dostupni endpoint ili izaberite raspoloživi tunel. Pregledajte otkrivene alate i testirajte poziv verzije u novom razgovoru. Dostupnost zavisi od naloga i radnog prostora. Povezivanje sa stvarnim ChatGPT nalogom nije verifikovano.

### Ostali klijenti

Za klijent koji podržava MCP stdio koristite putanju do `openagent-mcp.exe` bez argumenata. Za klijent sa Streamable HTTP podrškom koristite adresu pokrenutog servera dostupnu iz okruženja klijenta. Klijenti imaju različite formate konfiguracije. Sama podrška za MCP ne garantuje podršku za sve opcione mogućnosti protokola.

## 5. Provere i build

Iz korena projekta:

```powershell
cargo fmt --all --check
cargo test -p openagent-mcp
cargo test --workspace
cargo check --manifest-path apps\desktop\src-tauri\Cargo.toml
cargo test --manifest-path apps\desktop\src-tauri\Cargo.toml
```

Za produkcijski paket:

```powershell
Set-Location D:\OpenAgentOS\apps\desktop
cargo tauri build
```

Automatski MCP testovi proveravaju lokalni stdio i HTTP discovery i pozive. Desktop testovi proveravaju serijalizaciju profila i rezultata. Provera protokola ne predstavlja test konkretnog cloud naloga.

## 6. Otklanjanje problema

- **Discovery timed out** — proverite da li je server pokrenut i da li klijent vidi navedenu adresu ili izvršni fajl.
- **Bundled MCP server not found** — proverite da li je `openagent-mcp.exe` prisutan pored instaliranog desktop EXE-a.
- **Tool was not advertised** — ponovite discovery i izaberite alat iz aktuelne liste.
- **Arguments must be an object** — unesite JSON objekat, na primer `{}`, umesto niza.
- **Call timed out; outcome is unknown** — proverite stanje na serveru pre ponavljanja poziva.
- **Profile loading failed** — proverite da li su lokalne JSON datoteke profila čitljive i ispravne.
- **Klijent ne vidi server** — proverite format konfiguracije, putanju do EXE-a i transport koji klijent koristi.

## 7. Izvori za klijente

- Codex i primeri MCP konfiguracije — https://developers.openai.com/learn/docs-mcp
- ChatGPT povezivanje — https://developers.openai.com/plugins/deploy/connect-chatgpt
- VS Code konfiguracija — https://code.visualstudio.com/docs/agents/reference/mcp-configuration
- Claude Desktop lokalni MCP — https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop
- Claude udaljeni MCP — https://support.claude.com/en/articles/11175166-get-started-with-custom-connectors-using-remote-mcp

## 8. Rezultati verifikacije

| Klijent ili provera | Rezultat |
| --- | --- |
| Ugrađeni stdio MCP klijent | PASS — discovery i poziv verzije |
| Ugrađeni Streamable HTTP MCP klijent | PASS — discovery i poziv verzije |
| MCP Rust testovi | 6/6 PASS |
| VS Code 1.151.0 | Prikazuje `openagent` iz `.vscode/mcp.json`. Pokretanje je zaustavljeno dijalogom poverenja za workspace. Poziv iz VS Code nije potvrđen. |
| ChatGPT | Nije povezan sa stvarnim nalogom. |
| Codex, Claude Desktop, Cursor, Windsurf | Nisu pronađeni među lokalno registrovanim instaliranim aplikacijama; stvarne sesije nisu testirane. |

Za potvrdu spoljnog klijenta zabeležite discovery, poziv `openagent_version` i vraćenu vrednost. Klijentski dijalog poverenja ili potvrde rešava korisnik u samom klijentu. Desktop konzola trenutno nema dijalog za potvrdu svakog poziva.

Konfiguracija VS Code projekta nalazi se u `.vscode/mcp.json`. Putanja koristi `${workspaceFolder}` i odnosi se na release sidecar napravljen u ovom projektu.

## 9. Provera prompts i resources

Testovi koriste stvarni lokalni MCP server. Proveravaju listanje i čitanje resursa preko stdio i HTTP, listanje i preuzimanje promptova i grešku za nepoznat URI. Desktop konzola izlaže listu i čitanje istih stavki posle discovery-ja. Funkcije poput sampling i elicitation zavise od dodatnih mogućnosti klijenta i nisu implementirane u ovom izdanju.

## 10. Nezavisna provera MCP Inspector klijentom

MCP Inspector CLI je uspešno pozvao `openagent_version`, listao i preuzeo prompt, listao i pročitao resurs preko stdio i HTTP transporta. Ukupno 10/10 provera je prošlo.

Primeri iz korena projekta:

```powershell
npx --yes @modelcontextprotocol/inspector --cli .\apps\desktop\src-tauri\target\release\openagent-mcp.exe --method tools/list --format json
npx --yes @modelcontextprotocol/inspector --cli .\apps\desktop\src-tauri\target\release\openagent-mcp.exe --method prompts/list --format json
npx --yes @modelcontextprotocol/inspector --cli .\apps\desktop\src-tauri\target\release\openagent-mcp.exe --method resources/list --format json
```

Inspector zahteva Node.js i može preuzeti npm paket pri prvom pokretanju. Rezultat ove provere potvrđuje rad sa Inspector klijentom. Povezivanje ChatGPT naloga i ostalih klijenata zahteva zasebnu proveru u tim klijentima.
