$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$Candidates = @(
    (Join-Path $RepoRoot "dist\bob-pilot.exe"),
    "D:\ignore_sync\cargo-target\release\bob-pilot.exe",
    (Join-Path $RepoRoot "rust\target\release\bob-pilot.exe")
)
$Exe = $Candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $Exe) {
    Write-Error "bob-pilot.exe not built yet. Run: .\scripts\build-rs.ps1"
    exit 1
}
& $Exe hud @args
