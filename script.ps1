# Build, test and package Side with the `pack` binary.
$ErrorActionPreference = "Stop"

Set-Location -Path $PSScriptRoot

Write-Host "==> Running tests"
cargo test --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> Building release binaries"
cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$pack = Join-Path "target\release" "pack.exe"
if (-not (Test-Path $pack)) {
    Write-Error "pack binary not found at $pack"
    exit 1
}

if (-not (Test-Path "dist")) {
    New-Item -ItemType Directory -Path "dist" | Out-Null
}
$archive = Join-Path "dist" "side-windows.zip"

if (Test-Path "scripts") {
    & $pack "target/release" "scripts" $archive
} else {
    & $pack "target/release" $archive
}
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> Done: $archive"
