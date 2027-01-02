using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Text.RegularExpressions;
using System.Web.Script.Serialization;
using Microsoft.Win32;

[assembly: AssemblyTitle("DeskRuka Setup")]
[assembly: AssemblyProduct("DeskRuka")]
[assembly: AssemblyCompany("ljubonikol-png")]
[assembly: AssemblyCopyright("Copyright (c) 2026 ljubonikol-png")]
[assembly: AssemblyVersion("0.4.1.0")]
[assembly: AssemblyFileVersion("0.4.1.0")]
[assembly: AssemblyInformationalVersion("0.4.1")]

class Setup {
    static string[] Files = { "deskruka.exe", "pokreni-http.ps1", "MCP_MANUAL_EN.md", "MCP_MANUAL_SR.md" };
    const string Key = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\DeskRuka";
    const string Id = "deskruka", OldId = "openagent";
    static bool quiet, noconfig;

    static string Local(string path) {
        // DESKRUKA_TEST_LOCAL sluzi za proveru instalera bez diranja pravog profila.
        string root = Environment.GetEnvironmentVariable("DESKRUKA_TEST_LOCAL");
        if (String.IsNullOrEmpty(root)) root = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        return Path.Combine(root, path);
    }

    // Instalacija pod ranijim imenom, OpenAgent MCP.
    static string OldExe() { return Local(@"Programs\OpenAgentMCP\openagent-mcp.exe"); }

    static bool Same(object path, string exe) { return String.Equals(path as string, exe, StringComparison.OrdinalIgnoreCase); }

    static int Main(string[] args) {
        string dir = Local(@"Programs\DeskRuka");
        bool remove = false;
        foreach (string a in args) {
            if (a == "/uninstall") remove = true;
            else if (a == "/quiet") quiet = true;
            else if (a == "/noconfig") noconfig = true;
            else if (a.StartsWith("/dir=")) dir = Path.GetFullPath(a.Substring(5));
        }
        int code = 0;
        try { if (remove) Uninstall(dir); else Install(dir); }
        catch (Exception e) { Console.WriteLine("GRESKA / ERROR: " + e.Message); code = 1; }
        if (!quiet) { Console.WriteLine("Enter..."); Console.ReadLine(); }
        return code;
    }

    static void Install(string dir) {
        Directory.CreateDirectory(dir);
        // Pravila se prenose pre svega ostalog, da nova instalacija nijednom ne radi bez njih.
        string home = Environment.GetEnvironmentVariable("DESKRUKA_DIR");
        if (String.IsNullOrEmpty(home)) home = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".deskruka");
        string rules = Path.Combine(home, "policy.json");
        foreach (string oldRules in new[] { Local(@"DeskRuka\policy.json"), Local(@"OpenAgentOS\mcp\policy.json") })
            if (!noconfig && File.Exists(oldRules) && !File.Exists(rules)) {
                Directory.CreateDirectory(home);
                File.Copy(oldRules, rules);
            }
        foreach (string name in Files) {
            string target = Path.Combine(dir, name);
            // pokrenuti exe se ne moze prepisati, ali moze preimenovati
            if (File.Exists(target) && name.EndsWith(".exe")) {
                try { File.Delete(target); }
                catch (UnauthorizedAccessException) { File.Move(target, target + "." + DateTime.Now.Ticks + ".old"); }
            }
            using (Stream s = Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
            using (FileStream f = File.Create(target)) s.CopyTo(f);
        }
        string self = Assembly.GetExecutingAssembly().Location;
        string un = Path.Combine(dir, "uninstall.exe");
        if (!String.Equals(self, un, StringComparison.OrdinalIgnoreCase)) File.Copy(self, un, true);
        if (!noconfig) {
            using (RegistryKey k = Registry.CurrentUser.CreateSubKey(Key)) {
                k.SetValue("DisplayName", "DeskRuka");
                k.SetValue("DisplayVersion", "0.4.1");
                k.SetValue("InstallLocation", dir);
                k.SetValue("UninstallString", "\"" + un + "\" /uninstall /dir=\"" + dir + "\"");
            }
            string exe = Path.Combine(dir, Files[0]);
            bool claude = HasOldClaude(), codex = HasOldCodex();
#if CODEX
            codex = true;
#else
            if (!claude) claude = Ask("Dodati u Claude Desktop? / Add to Claude Desktop?");
#endif
            if (claude) { Config(exe, true); Console.WriteLine("Claude Desktop: OK - restartuj / restart"); }
            if (codex) { CodexConfig(exe, true); Console.WriteLine("Codex: " + CodexPath() + " - restartuj Codex / restart Codex"); }
            if (File.Exists(OldExe())) Console.WriteLine("Stari OpenAgent MCP ukloni u Windows Settings > Apps / Remove the old OpenAgent MCP there.");
        }
        Console.WriteLine("Instalirano / Installed: " + dir);
    }

    static bool Ask(string q) {
        if (!File.Exists(ConfigPath())) return false;
        if (quiet) return true;
        Console.Write(q + " [y/n] ");
        string a = (Console.ReadLine() ?? "").Trim().ToLower();
        return a == "y" || a == "d";
    }

    static string ConfigPath() {
        return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), @"Claude\claude_desktop_config.json");
    }

    static void Config(string exe, bool add) {
        string p = ConfigPath();
        if (!File.Exists(p)) return;
        var json = new JavaScriptSerializer();
        var root = json.Deserialize<Dictionary<string, object>>(File.ReadAllText(p)) ?? new Dictionary<string, object>();
        object o;
        var servers = root.TryGetValue("mcpServers", out o) ? (Dictionary<string, object>)o : new Dictionary<string, object>();
        if (add) {
            var entry = new Dictionary<string, object>();
            if (servers.TryGetValue(OldId, out o) && Same(Command(o), OldExe())) { entry = (Dictionary<string, object>)o; servers.Remove(OldId); }
            entry["command"] = exe;
            servers[Id] = entry;
        } else {
            if (!servers.TryGetValue(Id, out o) || !Same(Command(o), exe)) return;
            servers.Remove(Id);
        }
        root["mcpServers"] = servers;
        File.Copy(p, p + "." + DateTime.Now.ToString("yyyyMMdd_HHmmss") + ".bak", true);
        File.WriteAllText(p, json.Serialize(root));
    }

    static object Command(object server) {
        object cmd = null;
        var s = server as Dictionary<string, object>;
        if (s != null) s.TryGetValue("command", out cmd);
        return cmd;
    }

    static bool HasOldClaude() {
        if (!File.Exists(ConfigPath())) return false;
        var root = new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(File.ReadAllText(ConfigPath()));
        object o;
        var servers = root != null && root.TryGetValue("mcpServers", out o) ? o as Dictionary<string, object> : null;
        return servers != null && servers.TryGetValue(OldId, out o) && Same(Command(o), OldExe());
    }

    static string CodexPath() {
        string home = Environment.GetEnvironmentVariable("CODEX_HOME");
        if (String.IsNullOrEmpty(home)) home = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".codex");
        return Path.Combine(home, "config.toml");
    }

    static string Header(string id) { return @"^\s*\[\s*mcp_servers\s*\.\s*(" + id + "|\"" + id + "\"|'" + id + @"')\s*"; }

    // Red "command" u [mcp_servers.id], ili -1.
    static int CommandLine(List<string> lines, string id) {
        int start = lines.FindIndex(l => Regex.IsMatch(l, Header(id) + @"\]"));
        if (start < 0) return -1;
        int end = lines.FindIndex(start + 1, IsHeader);
        if (end < 0) end = lines.Count;
        return lines.FindIndex(start + 1, end - start - 1, l => Regex.IsMatch(l, @"^\s*command\s*="));
    }

    static string TomlValue(string line) {
        Match m = Regex.Match(line, @"=\s*(?:'([^']*)'|""((?:[^""\\]|\\.)*)"")");
        return m.Groups[1].Success ? m.Groups[1].Value : Regex.Replace(m.Groups[2].Value, @"\\(.)", "$1");
    }

    static bool HasOldCodex() {
        if (!File.Exists(CodexPath())) return false;
        var lines = new List<string>(File.ReadAllText(CodexPath()).Replace("\r\n", "\n").Split('\n'));
        int cmd = CommandLine(lines, OldId);
        return cmd >= 0 && Same(TomlValue(lines[cmd]), OldExe());
    }

    // Menja samo [mcp_servers.deskruka]; ostatak config.toml ostaje netaknut, ukljucujuci komentare.
    static void CodexConfig(string exe, bool add) {
        string p = CodexPath();
        string old = File.Exists(p) ? File.ReadAllText(p) : "";
        string nl = old.Contains("\r\n") || old == "" ? "\r\n" : "\n";
        var lines = new List<string>(old.Replace("\r\n", "\n").Split('\n'));
        // Stari odeljak samo menja ime, pa dozvole i ostala podesavanja u njemu ostaju.
        if (add && HasOldCodex() && !lines.Exists(l => Regex.IsMatch(l, Header(Id) + @"[\].]")))
            for (int i = 0; i < lines.Count; i++)
                if (Regex.IsMatch(lines[i], Header(OldId) + @"[\].]")) lines[i] = new Regex(OldId).Replace(lines[i], Id, 1);
        int start = lines.FindIndex(l => Regex.IsMatch(l, Header(Id) + @"\]"));
        int cmd = CommandLine(lines, Id);
        if (add) {
            string line = "command = " + (exe.Contains("'") ? "\"" + exe.Replace("\\", "\\\\") + "\"" : "'" + exe + "'");
            if (cmd >= 0) lines[cmd] = line;
            else if (start >= 0 || Regex.IsMatch(old, @"(?m)^\s*(mcp_servers\s*=|mcp_servers\s*\.\s*[""']?deskruka|[""']?deskruka[""']?\s*[=.])"))
                throw new Exception("deskruka vec postoji u drugom obliku, izmeni rucno / already configured differently, edit manually: " + p);
            else {
                while (lines.Count > 0 && lines[lines.Count - 1].Trim() == "") lines.RemoveAt(lines.Count - 1);
                if (lines.Count > 0) lines.Add("");
                // Codex podrazumevano prekida alat posle 60 s, a PowerShell alat dozvoljava 120 s i vise.
                lines.AddRange(new[] { "[mcp_servers.deskruka]", line, "tool_timeout_sec = 600", "" });
            }
        } else {
            if (cmd < 0) return;
            if (!Same(TomlValue(lines[cmd]), exe)) return;
            var keep = new List<string>();
            bool skip = false;
            foreach (string l in lines) {
                if (IsHeader(l)) skip = Regex.IsMatch(l, Header(Id) + @"[\].]");
                if (!skip) keep.Add(l);
            }
            lines = keep;
        }
        string text = String.Join(nl, lines);
        if (text == old) return;
        Directory.CreateDirectory(Path.GetDirectoryName(p));
        if (File.Exists(p)) File.Copy(p, p + "." + DateTime.Now.ToString("yyyyMMdd_HHmmss") + ".bak", true);
        File.WriteAllText(p, text);
    }

    static bool IsHeader(string l) { return Regex.IsMatch(l, @"^\s*\[\[?[^\[\]]+\]\]?\s*(#.*)?$"); }

    static void Uninstall(string dir) {
        if (!noconfig) {
            Config(Path.Combine(dir, Files[0]), false);
            CodexConfig(Path.Combine(dir, Files[0]), false);
            Registry.CurrentUser.DeleteSubKey(Key, false);
        }
        foreach (string name in Files) {
            string t = Path.Combine(dir, name);
            if (File.Exists(t)) {
                try { File.Delete(t); }
                catch (UnauthorizedAccessException) { Console.WriteLine("U upotrebi, ugasi AI klijenta / In use: " + t); }
            }
        }
        // uninstall.exe ne moze da obrise sam sebe dok radi; rmdir brise folder samo ako je prazan
        string un = Path.Combine(dir, "uninstall.exe");
        var psi = new ProcessStartInfo("cmd.exe", "/c ping -n 3 127.0.0.1 >nul & del \"" + un + "\" & rmdir \"" + dir + "\"");
        psi.CreateNoWindow = true; psi.UseShellExecute = false;
        psi.WorkingDirectory = Path.GetTempPath();
        Process.Start(psi);
        Console.WriteLine("Deinstalirano / Uninstalled.");
    }
}