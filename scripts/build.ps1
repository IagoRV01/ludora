# Build ludora (release) and copy the exe to ./target. Leaves 2 CPU threads free.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$jobs = [Math]::Max(1, [Environment]::ProcessorCount - 2)
Push-Location (Join-Path $root 'source')
try {
    cargo build --release -j $jobs
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    cargo test --release -j $jobs
    if ($LASTEXITCODE -ne 0) { throw 'tests failed' }
} finally { Pop-Location }
New-Item -ItemType Directory -Force (Join-Path $root 'target') | Out-Null
foreach ($b in "ludora", "ludora-menu") { Copy-Item (Join-Path $root "debug/cargo/release/$b.exe") (Join-Path $root "target/$b.exe") -Force }
Write-Host "OK -> $(Join-Path $root 'target/ludora.exe')"
