[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

$rustBin = Join-Path $env:USERPROFILE '.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin'
if ((Test-Path $rustBin) -and ($env:Path -notlike "*$rustBin*")) {
    $env:Path = "$rustBin;$env:Path"
}

foreach ($cmd in @('cargo', 'node', 'pnpm')) {
    if (-not (Get-Command $cmd -ErrorAction SilentlyContinue)) {
        throw "Required tool '$cmd' was not found on PATH. See REQUIREMENTS.md."
    }
}

Write-Host '==> Building Rust release binary (gltech_rust_check.exe)...'
Push-Location $root
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

Write-Host '==> Installing dashboard dependencies with pnpm...'
pnpm --dir (Join-Path $root 'dashboard') install
if ($LASTEXITCODE -ne 0) { throw "pnpm install failed with exit code $LASTEXITCODE" }

Write-Host 'Setup complete. Start the platform with: .\scripts\dev.ps1'
