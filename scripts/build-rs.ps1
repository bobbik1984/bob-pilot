param(
    [switch]$Offline,
    [switch]$SkipBuild,
    [switch]$CandidateOnly,
    [switch]$DebugCandidate,
    [ValidateSet("catalog","thinking","vision","af01","af01b","af01c","p12","p13","p13b","p12c","p12d","p12e","p14","p14b","p14c","p14d","p20","p20a","p20b","p20b-slow","p20b-dots","p21","p22","p22b","p22c","onboarding","starter","p23","p23a","p23b","p23c","p23d","p24","p26","p26b","p27","p27b","p27c","p28","p28b","p28c","p28d","p28e","p28f","p28g","p28h","p29","p30","p31","p32","p32b","p32c","p32d","p33","p34","p35","p35b","p35c","p35d","p35e","p35f","p36","p36b","p36c","p36d","of03","of03b","of03c","of03d","of03e","of03f","of05","of05b","of05c","of05d","rc1","rc1b","rc1c","rc1d","rc2","rc2b","rc2c","rc3","rc3b","rc3c","rc3d","rc3e","rc3f","rc3g","rc4","rc4b","rc4c","rc4d","rc4e","rc5","rc5b","rc5c","rc5d","rc5e","rc5f","rc6","rc6b","rc6c")][string]$CandidateTag = "catalog",
    [switch]$KillHud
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

function Sync-ExeSafe {
    param(
        [Parameter(Mandatory = $true)][string]$Source,
        [Parameter(Mandatory = $true)][string]$Dest
    )
    $DestDir = Split-Path -Parent $Dest
    if (-not (Test-Path -LiteralPath $DestDir)) {
        New-Item -ItemType Directory -Path $DestDir -Force | Out-Null
    }
    $BaseName = Split-Path -Leaf $Dest
    # Opportunistically clean up previously rotated binaries once no longer locked.
    Get-ChildItem -LiteralPath $DestDir -Filter "$BaseName.old.*" -ErrorAction SilentlyContinue | ForEach-Object {
        Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue
    }
    try {
        Copy-Item -LiteralPath $Source -Destination $Dest -Force -ErrorAction Stop
    } catch {
        # Live MCP or HUD process holds an execution mapping; Windows allows in-place rename
        # so we can update the path cleanly WITHOUT killing any active session.
        if (Test-Path -LiteralPath $Dest) {
            $Stamp = Get-Date -Format "yyyyMMddHHmmss"
            $Backup = "$Dest.old.$Stamp"
            Rename-Item -LiteralPath $Dest -NewName (Split-Path -Leaf $Backup) -Force -ErrorAction Stop
            Write-Host "Rotated in-use binary to $(Split-Path -Leaf $Backup) (live MCP/HUD sessions kept running)."
        }
        Copy-Item -LiteralPath $Source -Destination $Dest -Force -ErrorAction Stop
    }
}

# Never kill live `bob-pilot.exe mcp` sessions; optionally stop only non-MCP HUD processes.
if ($DebugCandidate -and -not $CandidateOnly) {
    throw "DebugCandidate requires CandidateOnly."
}
$ProfileDir = if ($DebugCandidate) { "debug" } else { "release" }
if ($CandidateOnly -and ($SkipBuild -or $KillHud)) {
    throw "CandidateOnly requires a fresh build and cannot stop a HUD."
}
if ($KillHud) {
    $HudProcs = Get-CimInstance Win32_Process -Filter "Name = 'bob-pilot.exe'" -ErrorAction SilentlyContinue |
        Where-Object { $_.CommandLine -notmatch '\bmcp\b' }
    foreach ($P in $HudProcs) {
        Write-Host "Stopping HUD process PID $($P.ProcessId)..."
        Stop-Process -Id $P.ProcessId -Force -ErrorAction SilentlyContinue
    }
    if ($HudProcs) {
        Start-Sleep -Milliseconds 250
    }
}

# Use the same target directory for path remapping and artifact discovery.
$Meta = & cargo metadata --offline --format-version 1 --no-deps --manifest-path $ManifestPath | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw "Cannot resolve Cargo build paths." }

function Get-ReleaseRustFlags {
    # Encode each argument separately so spaces in local paths are preserved.
    $Flags = @()
    if ($env:CARGO_ENCODED_RUSTFLAGS) {
        $Flags += $env:CARGO_ENCODED_RUSTFLAGS.Split([char]31)
    } elseif ($env:RUSTFLAGS) {
        $Flags += $env:RUSTFLAGS -split '\s+' | Where-Object { $_ }
    }
    $CargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME ".cargo" }
    $Sysroot = & rustc --print sysroot
    if ($LASTEXITCODE -ne 0) { throw "Cannot resolve Rust sysroot." }
    # rustc uses the last matching prefix. Keep the most specific mappings last.
    $Paths = [ordered]@{}
    $Paths[$HOME] = "home"
    $Paths[$RepoRoot] = "."
    $Paths[$Sysroot] = "toolchain"
    $Paths[$Meta.target_directory] = "target"
    $Paths[$CargoHome] = "cargo"
    $Registry = Join-Path $CargoHome "registry\src"
    if (Test-Path -LiteralPath $Registry) {
        foreach ($Index in (Get-ChildItem -LiteralPath $Registry -Directory)) {
            $Paths[$Index.FullName] = "deps"
        }
    }
    foreach ($Path in $Paths.Keys) {
        $Flags += "--remap-path-prefix=$Path=$($Paths[$Path])"
        $Flags += "--remap-path-prefix=$($Path.Replace('\','/'))=$($Paths[$Path])"
    }
    return ($Flags -join [char]31)
}

if (-not $SkipBuild) {
    $CargoArgs = @("build", "--manifest-path", $ManifestPath)
    if (-not $DebugCandidate) { $CargoArgs += "--release" }
    if ($Offline) {
        $CargoArgs += "--offline"
    }
    Write-Host "Running: cargo $($CargoArgs -join ' ')"
    $PreviousFlags = $env:CARGO_ENCODED_RUSTFLAGS
    $PreviousTag = $env:BOB_PILOT_PREVIEW_TAG
    try {
        $env:BOB_PILOT_PREVIEW_TAG = if ($CandidateOnly) { if ($CandidateTag.StartsWith("rc")) { "RC" + $CandidateTag.Substring(2) } elseif ($CandidateTag.StartsWith("of")) { "OF" + $CandidateTag.Substring(2) } else { "P" + $CandidateTag.Substring(1) } } else { $null }
        if (-not $DebugCandidate) { $env:CARGO_ENCODED_RUSTFLAGS = Get-ReleaseRustFlags }
        & cargo @CargoArgs
    } finally {
        $env:BOB_PILOT_PREVIEW_TAG = $PreviousTag
        $env:CARGO_ENCODED_RUSTFLAGS = $PreviousFlags
    }
    if ($LASTEXITCODE -ne 0) {
        Write-Error "cargo build failed with exit code $LASTEXITCODE"
        exit $LASTEXITCODE
    }
}

# Resolve target directory dynamically via cargo metadata so global config.toml overrides work cleanly.
$SourceExe = $null
if ($Meta.target_directory) {
    $Candidate = Join-Path $Meta.target_directory "$ProfileDir\bob-pilot.exe"
    if (Test-Path -LiteralPath $Candidate) {
        $SourceExe = $Candidate
    }
}

if (-not $SourceExe) {
    $Fallback = Join-Path $RepoRoot "rust\target\$ProfileDir\bob-pilot.exe"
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

if ($CandidateOnly) {
    $Suffix = if ($DebugCandidate) { "-debug" } else { "" }
    $Preview = Join-Path $DistDir "bob-pilot-$CandidateTag$Suffix-preview.exe"
    Copy-Item -LiteralPath $SourceExe -Destination $Preview -Force
    Write-Host "Candidate only: $Preview"
    return
}
Sync-ExeSafe -Source $SourceExe -Dest $DistExe

$StableExe = $null
if ($env:LOCALAPPDATA) {
    $StableDir = Join-Path $env:LOCALAPPDATA "bob-pilot\bin"
    $StableExe = Join-Path $StableDir "bob-pilot.exe"
    Sync-ExeSafe -Source $SourceExe -Dest $StableExe
}

$SizeBytes = (Get-Item -LiteralPath $DistExe).Length
$SizeMB = [Math]::Round($SizeBytes / 1MB, 2)
Write-Host "Synced deliverable: $DistExe ($SizeMB MB / $SizeBytes bytes)"
if ($StableExe) {
    Write-Host "Stable install:     $StableExe"
}
Write-Host "Source artifact:    $SourceExe"
Write-Host "Note: dist\ is gitignored. Run .\scripts\launch-hud-rs.ps1 to launch."
