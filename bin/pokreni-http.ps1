$f = "$env:USERPROFILE\.deskruka\mcp-token.txt"
$old = "$env:LOCALAPPDATA\OpenAgentOS\mcp-token.txt"
if (!(Test-Path $f) -and (Test-Path $old)) {
    New-Item -ItemType Directory -Force (Split-Path $f) | Out-Null
    Copy-Item $old $f
}
if (!(Test-Path $f)) {
    New-Item -ItemType Directory -Force (Split-Path $f) | Out-Null
    $b = New-Object byte[] 32
    [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b)
    [IO.File]::WriteAllText($f, ([BitConverter]::ToString($b) -replace '-', ''))
}
$env:DESKRUKA_HTTP_TOKEN = [IO.File]::ReadAllText($f).Trim()
Write-Host "Token je u: $f"
& "$PSScriptRoot\deskruka.exe" --http 8765