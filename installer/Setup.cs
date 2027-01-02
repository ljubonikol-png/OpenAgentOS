using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Text.RegularExpressions;
using System.Web.Script.Serialization;
using Microsoft.Win32;

[assembly: AssemblyTitle("OpenAgent MCP Setup")]
[assembly: AssemblyProduct("OpenAgent MCP")]
[assembly: AssemblyCompany("ljubonikol-png")]
[assembly: AssemblyCopyright("Copyright (c) 2026 ljubonikol-png")]
[assembly: AssemblyVersion("0.3.0.0")]
[assembly: AssemblyFileVersion("0.3.0.0")]
[assembly: AssemblyInformationalVersion("0.3.0")]

class Setup {
    static string[] Files = { "openagent-mcp.exe", "pokreni-http.ps1", "MCP_MANUAL_EN.md", "MCP_MANUAL_SR.md" };
    const string Key = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenAgentMCP";
    static bool quiet, noconfig;

    static int Main(string[] args) {
        string dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), @"Programs\OpenAgentMCP");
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
                k.SetValue("DisplayName", "OpenAgent MCP");
                k.SetValue("DisplayVersion", "0.3.0");
                k.SetValue("InstallLocation", dir);
                k.SetValue("UninstallString", "\"" + un + "\" /uninstall /dir=\"" + dir + "\"");
            }
#if CODEX
            CodexConfig(Path.Combine(dir, Files[0]), true);
            Console.WriteLine("Codex: " + CodexPath() + " - restartuj Codex / restart Codex");
#else
            if (Ask("Dodati u Claude Desktop? / Add to Claude Desktop?")) Config(Path.Combine(dir, Files[0]), true);
#endif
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
            servers["openagent"] = new Dictionary<string, object> { { "command", exe } };
        } else {
            if (!servers.TryGetValue("openagent", out o)) return;
            object cmd;
            if (!((Dictionary<string, object>)o).TryGetValue("command", out cmd) || !String.Equals(cmd as string, exe, StringComparison.OrdinalIgnoreCase)) return;
            servers.Remove("openagent");
        }
        root["mcpServers"] = servers;
        File.Copy(p, p + "." + DateTime.Now.ToString("yyyyMMdd_HHmmss") + ".bak", true);
        File.WriteAllText(p, json.Serialize(root));
    }

    static string CodexPath() {
        string home = Environment.GetEnvironmentVariable("CODEX_HOME");
        if (String.IsNullOrEmpty(home)) home = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".codex");
        return Path.Combine(home, "config.toml");
    }

    // Menja samo [mcp_servers.openagent]; ostatak config.toml ostaje netaknut, ukljucujuci komentare.
    static void CodexConfig(string exe, bool add) {
        const string name = @"^\s*\[\s*mcp_servers\s*\.\s*(openagent|""openagent""|'openagent')\s*";
        string p = CodexPath();
        string old = File.Exists(p) ? File.ReadAllText(p) : "";
        string nl = old.Contains("\r\n") || old == "" ? "\r\n" : "\n";
        var lines = new List<string>(old.Replace("\r\n", "\n").Split('\n'));
        int start = lines.FindIndex(l => Regex.IsMatch(l, name + @"\]"));
        int cmd = -1;
        if (start >= 0) {
            int end = lines.FindIndex(start + 1, IsHeader);
            if (end < 0) end = lines.Count;
            cmd = lines.FindIndex(start + 1, end - start - 1, l => Regex.IsMatch(l, @"^\s*command\s*="));
        }
        if (add) {
            string line = "command = " + (exe.Contains("'") ? "\"" + exe.Replace("\\", "\\\\") + "\"" : "'" + exe + "'");
            if (cmd >= 0) lines[cmd] = line;
            else if (start >= 0 || Regex.IsMatch(old, @"(?m)^\s*(mcp_servers\s*=|mcp_servers\s*\.\s*[""']?openagent|[""']?openagent[""']?\s*[=.])"))
                throw new Exception("openagent vec postoji u drugom obliku, izmeni rucno / already configured differently, edit manually: " + p);
            else {
                while (lines.Count > 0 && lines[lines.Count - 1].Trim() == "") lines.RemoveAt(lines.Count - 1);
                if (lines.Count > 0) lines.Add("");
                // Codex podrazumevano prekida alat posle 60 s, a PowerShell alat dozvoljava 120 s i vise.
                lines.AddRange(new[] { "[mcp_servers.openagent]", line, "tool_timeout_sec = 600", "" });
            }
        } else {
            if (cmd < 0) return;
            Match m = Regex.Match(lines[cmd], @"=\s*(?:'([^']*)'|""((?:[^""\\]|\\.)*)"")");
            string current = m.Groups[1].Success ? m.Groups[1].Value : Regex.Replace(m.Groups[2].Value, @"\\(.)", "$1");
            if (!String.Equals(current, exe, StringComparison.OrdinalIgnoreCase)) return;
            var keep = new List<string>();
            bool skip = false;
            foreach (string l in lines) {
                if (IsHeader(l)) skip = Regex.IsMatch(l, name + @"[\].]");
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