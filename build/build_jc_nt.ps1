param(
    [Parameter(Mandatory = $true)]
    [string]$PythonHome,
    [string]$ExecutorName = "jc-executor.exe"
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$Python = Join-Path $PythonHome "Scripts/python.exe"
if (-not (Test-Path $Python)) {
    throw "Python executable not found: $Python"
}

$env:PYO3_PYTHON = $Python
Push-Location $Root
try {
    cargo build --release -p jc-worker -p jc-executor
    New-Item -ItemType Directory -Force -Path dist, dist/script | Out-Null
    Copy-Item -Force target/release/jc-worker.exe dist/jc-worker.exe
    Copy-Item -Force target/release/jc-executor.exe (Join-Path dist $ExecutorName)
    Copy-Item -Force crates/jc-executor/job_center_executor.template.toml dist/job_center_executor.toml
    Copy-Item -Force crates/jc-worker/job_center_worker.template.toml dist/job_center_worker.toml
    Copy-Item -Recurse -Force crates/jc-worker/script/* dist/script/
}
finally {
    Pop-Location
}
