Set-Location (Split-Path $PSScriptRoot)
cargo build --release -p openagent-mcp-stdio
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
$csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
# CODEX varijanta registruje server u Codex config.toml umesto u Claude Desktop
foreach ($v in @('OpenAgentMCP-Setup-0.3.0', ''), @('OpenAgentMCP-Codex-Setup-0.3.0', 'CODEX')) {
  $define = if ($v[1]) { "/define:$($v[1])" }
  & $csc /nologo /target:exe /platform:x64 $define "/out:dist\$($v[0]).exe" /r:System.Web.Extensions.dll `
    '/resource:target\release\openagent-mcp-stdio.exe,openagent-mcp.exe' `
    '/resource:bin\pokreni-http.ps1,pokreni-http.ps1' `
    '/resource:docs\MCP_MANUAL_EN.md,MCP_MANUAL_EN.md' `
    '/resource:docs\MCP_MANUAL_SR.md,MCP_MANUAL_SR.md' installer\Setup.cs
  if ($LASTEXITCODE -ne 0) { throw 'csc failed' }
}
