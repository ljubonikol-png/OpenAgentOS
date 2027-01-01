Set-Location (Split-Path $PSScriptRoot)
cargo build --release -p openagent-mcp-stdio
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
$csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
& $csc /nologo /target:exe /platform:x64 /out:dist\OpenAgentMCP-Setup-0.1.0.exe /r:System.Web.Extensions.dll `
  /resource:target\release\openagent-mcp-stdio.exe,openagent-mcp.exe `
  /resource:bin\pokreni-http.ps1,pokreni-http.ps1 `
  /resource:docs\MCP_MANUAL_EN.md,MCP_MANUAL_EN.md `
  /resource:docs\MCP_MANUAL_SR.md,MCP_MANUAL_SR.md installer\Setup.cs
if ($LASTEXITCODE -ne 0) { throw 'csc failed' }