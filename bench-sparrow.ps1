[CmdletBinding()]
param(
    [string]$InputDir,
    [ValidateRange(0, 2147483647)]
    [int]$Limit = 0,
    [ValidateRange(301, 120000)]
    [int]$TimeLimitMs = 15000,
    [uint64]$Seed = 42,
    [ValidateSet('sparrow', 'hpfn')]
    [string]$Solver = 'sparrow'
)

$ErrorActionPreference = 'Stop'
if (-not $InputDir) {
    $InputDir = Join-Path $PSScriptRoot 'data/train'
}
$binary = Join-Path $PSScriptRoot 'target/release/gltech_rust_check.exe'
if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {
    throw 'Build the release binary first with cargo build --release.'
}

$inputs = @(Get-ChildItem -LiteralPath $InputDir -Filter 'set_*.json' -File | Sort-Object Name)
if ($inputs.Count -eq 0) {
    throw "No set_*.json files found in $InputDir"
}
if ($Limit -gt 0) {
    $inputs = @($inputs | Select-Object -First $Limit)
}

$runId = '{0}-{1}' -f (Get-Date -Format 'yyyyMMdd-HHmmss'), [guid]::NewGuid().ToString('N').Substring(0, 8)
$reportDir = Join-Path $PSScriptRoot "results/$Solver-$runId"
$null = New-Item -Path $reportDir -ItemType Directory

$failed = 0
for ($i = 0; $i -lt $inputs.Count; $i++) {
    $file = $inputs[$i]
    $label = '[{0}/{1}] {2}' -f ($i + 1), $inputs.Count, $file.Name
    $csv = Join-Path $reportDir ($file.BaseName + '.csv')
    $arguments = @(
        'bench', '--profile', 'contest', '--input', $file.FullName,
        '--solver', $Solver, '--seed', $Seed, '--time-limit-ms', $TimeLimitMs,
        '--safety-overhead-ms', 300, '--output', $csv
    )

    Write-Host "$label ... " -NoNewline
    $log = & {
        $ErrorActionPreference = 'Continue'
        & $binary @arguments 2>&1
    }
    $exitCode = $LASTEXITCODE
    $row = if (Test-Path -LiteralPath $csv -PathType Leaf) {
        Import-Csv -LiteralPath $csv | Select-Object -First 1
    }
    if (-not $row) {
        $failed++
        Write-Host "cli_error (exit $exitCode)"
        $log | ForEach-Object { Write-Host $_ }
    } elseif ($row.status -ne 'ok') {
        $failed++
        Write-Host ('{0} | {1}' -f $row.status, $row.error_message)
    } else {
        Write-Host ('{0} sets | {1:N2}% used | {2:N2} mm2 waste | {3:N2} ms' -f
            $row.complete_sets, [double]$row.utilization_pct,
            [double]$row.waste_area_mm2, [double]$row.solver_elapsed_ms)
    }
}

Write-Host ('{0}/{1} succeeded. CSV files: {2}' -f ($inputs.Count - $failed), $inputs.Count, $reportDir)
if ($failed -gt 0) {
    exit 1
}
