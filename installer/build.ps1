Set-Location (Split-Path $PSScriptRoot)
cargo build --release -p deskruka
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
$csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
# CODEX varijanta registruje server u Codex config.toml umesto u Claude Desktop
foreach ($v in @('DeskRuka-Setup-0.4.1', ''), @('DeskRuka-Codex-Setup-0.4.1', 'CODEX')) {
  $define = if ($v[1]) { "/define:$($v[1])" }
  & $csc /nologo /target:exe /platform:x64 $define "/out:dist\$($v[0]).exe" /r:System.Web.Extensions.dll `
    '/resource:target\release\deskruka.exe,deskruka.exe' `
    '/resource:bin\pokreni-http.ps1,pokreni-http.ps1' `
    '/resource:docs\MCP_MANUAL_EN.md,MCP_MANUAL_EN.md' `
    '/resource:docs\MCP_MANUAL_SR.md,MCP_MANUAL_SR.md' installer\Setup.cs
  if ($LASTEXITCODE -ne 0) { throw 'csc failed' }
}
