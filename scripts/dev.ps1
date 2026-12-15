[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$binary = Join-Path $root 'target\release\gltech_rust_check.exe'

if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {
    throw "Missing $binary. Run .\scripts\setup.ps1 first."
}

if (-not (Get-Command 'pnpm' -ErrorAction SilentlyContinue)) {
    throw "Required tool 'pnpm' was not found on PATH. See REQUIREMENTS.md."
}

Write-Host 'Starting GL-Tech Nesting Bench (Backend :3001 + Frontend :5173)...'
pnpm --dir (Join-Path $root 'dashboard') dev
