param(
    [switch]$Offline,
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$ManifestPath = Join-Path $RepoRoot "rust\Cargo.toml"
$DistDir = Join-Path $RepoRoot "dist"
$DistExe = Join-Path $DistDir "bob-pilot.exe"

if (-not (Test-Path -LiteralPath $ManifestPath)) {
    Write-Error "Cargo manifest not found: $ManifestPath"
    exit 1
}

# Stop running bob-pilot.exe instances so overwriting the binary does not fail with Access Denied.
$Running = Get-Process -Name "bob-pilot" -ErrorAction SilentlyContinue
if ($Running) {
    $Count = ($Running | Measure-Object).Count
    Write-Host "Stopping $Count running bob-pilot process(es)..."
    $Running | Stop-Process -Force -ErrorAction Stop
    Start-Sleep -Milliseconds 300
}

if (-not $SkipBuild) {
    $CargoArgs = @("build", "--release", "--manifest-path", $ManifestPath)
    if ($Offline) {
        $CargoArgs += "--offline"
    }
    Write-Host "Running: cargo $($CargoArgs -join ' ')"
    & cargo @CargoArgs
    if ($LASTEXITCODE -ne 0) {
        Write-Error "cargo build failed with exit code $LASTEXITCODE"
        exit $LASTEXITCODE
    }
}

# Resolve target directory dynamically via cargo metadata so global config.toml overrides work cleanly.
$SourceExe = $null
$MetaJson = & cargo metadata --format-version 1 --no-deps --manifest-path $ManifestPath 2>$null
if ($LASTEXITCODE -eq 0 -and $MetaJson) {
    $Meta = $MetaJson | ConvertFrom-Json
    if ($Meta.target_directory) {
        $Candidate = Join-Path $Meta.target_directory "release\bob-pilot.exe"
        if (Test-Path -LiteralPath $Candidate) {
            $SourceExe = $Candidate
        }
    }
}

if (-not $SourceExe) {
    $Fallback = Join-Path $RepoRoot "rust\target\release\bob-pilot.exe"
    if (Test-Path -LiteralPath $Fallback) {
        $SourceExe = $Fallback
    }
}

if (-not $SourceExe) {
    Write-Error "Could not locate compiled release binary bob-pilot.exe."
    exit 1
}

if (-not (Test-Path -LiteralPath $DistDir)) {
    New-Item -ItemType Directory -Path $DistDir -Force | Out-Null
}

Copy-Item -LiteralPath $SourceExe -Destination $DistExe -Force

$StableExe = $null
if ($env:LOCALAPPDATA) {
    $StableDir = Join-Path $env:LOCALAPPDATA "bob-pilot\bin"
    if (-not (Test-Path -LiteralPath $StableDir)) {
        New-Item -ItemType Directory -Path $StableDir -Force | Out-Null
    }
    $StableExe = Join-Path $StableDir "bob-pilot.exe"
    Copy-Item -LiteralPath $SourceExe -Destination $StableExe -Force
}

$SizeBytes = (Get-Item -LiteralPath $DistExe).Length
$SizeMB = [Math]::Round($SizeBytes / 1MB, 2)
Write-Host "Synced deliverable: $DistExe ($SizeMB MB / $SizeBytes bytes)"
if ($StableExe) {
    Write-Host "Stable install:     $StableExe"
}
Write-Host "Source artifact:    $SourceExe"
Write-Host "Note: dist\ is gitignored. Run .\scripts\launch-hud-rs.ps1 to launch."
