$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$Candidates = @(
    if ($env:LOCALAPPDATA) { Join-Path $env:LOCALAPPDATA "bob-pilot\bin\bob-pilot.exe" }
    Join-Path $RepoRoot "dist\bob-pilot.exe"
)
$Exe = $Candidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
if (-not $Exe) {
    Write-Error "bob-pilot.exe not built yet. Run: .\scripts\build-rs.ps1"
    exit 1
}
# Keep the interactive HUD independent from the caller's console.
$HudArgs = @("hud") + @($args)
Start-Process -FilePath $Exe -ArgumentList $HudArgs -WindowStyle Hidden
