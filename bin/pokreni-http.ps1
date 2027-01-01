$f = "$env:LOCALAPPDATA\OpenAgentOS\mcp-token.txt"
if (!(Test-Path $f)) {
    New-Item -ItemType Directory -Force (Split-Path $f) | Out-Null
    $b = New-Object byte[] 32
    [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b)
    [IO.File]::WriteAllText($f, ([BitConverter]::ToString($b) -replace '-', ''))
}
$env:OPENAGENT_MCP_HTTP_TOKEN = [IO.File]::ReadAllText($f).Trim()
Write-Host "Token je u: $f"
& "$PSScriptRoot\openagent-mcp.exe" --http 8765