param(
    [switch]$Full
)
$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$env:PYTHONPATH = Join-Path $RepoRoot "src"
if ($Full) {
    python -X utf8 -m bob_pilot.cli ui --full @args
} else {
    python -X utf8 -m bob_pilot.cli ui @args
}
