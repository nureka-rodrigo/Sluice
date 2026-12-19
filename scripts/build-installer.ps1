# Builds the NSIS setup file: the release service and CLI, copied next to the
# app as Tauri sidecars, then the Tauri bundle.
#
#   scripts\build-installer.ps1 [-Version x.y.z]
#
# The last line printed is the path of the setup file. -Version overrides the
# version in tauri.conf.json for this build only, so a second, higher-versioned
# setup file can be made to test upgrades.
#
# The sidecars are listed in tauri.installer.conf.json, not in tauri.conf.json,
# because Tauri's build script fails when a listed sidecar is missing and that
# would break a plain `cargo build` or `cargo test`.

param([string]$Version = '')

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Run([string]$What, [scriptblock]$Command) {
    & $Command
    if ($LASTEXITCODE -ne 0) { throw "$What failed with exit code $LASTEXITCODE." }
}

$hostLine = (& rustc -vV) | Where-Object { $_ -like 'host:*' }
$triple = ($hostLine -replace '^host:\s*', '').Trim()
if (-not $triple) { throw 'Could not read the Rust host target from rustc -vV.' }

Run 'Building the service and CLI' { cargo build --release --locked -p sluice-daemon -p sluice-cli }

$binaries = Join-Path $root 'app\src-tauri\binaries'
New-Item -ItemType Directory -Force -Path $binaries | Out-Null
foreach ($name in 'sluiced', 'sluice') {
    Copy-Item -LiteralPath (Join-Path $root "target\release\$name.exe") `
        -Destination (Join-Path $binaries "$name-$triple.exe") -Force
}

$config = Get-Content -Raw -LiteralPath (Join-Path $root 'app\src-tauri\tauri.conf.json') | ConvertFrom-Json
if (-not $Version) { $Version = $config.version }

$installerConfig = Join-Path $root 'app\src-tauri\tauri.installer.conf.json'
$arguments = @('--bundles', 'nsis', '--config', $installerConfig)
$override = $null
if ($Version -ne $config.version) {
    $override = Join-Path ([System.IO.Path]::GetTempPath()) "sluice-version-$Version.json"
    Set-Content -LiteralPath $override -Value ('{"version":"' + $Version + '"}') -Encoding ASCII
    $arguments += @('--config', $override)
}

try {
    Run 'The Tauri build' { pnpm --dir app tauri build @arguments }
} finally {
    if ($override) { Remove-Item -LiteralPath $override -Force -ErrorAction SilentlyContinue }
}

$setup = Join-Path $root "target\release\bundle\nsis\Sluice_${Version}_x64-setup.exe"
if (-not (Test-Path -LiteralPath $setup)) { throw "The setup file was not produced: $setup" }
Write-Output $setup
