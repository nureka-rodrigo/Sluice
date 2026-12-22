# One step to see the live app while developing.
#
#   pnpm dev:live        (or double-click scripts\dev.cmd)
#
# Builds sluiced, starts it elevated (one UAC prompt), then runs the GUI as
# your normal user with `pnpm app:dev`. When the GUI exits, the daemon is
# stopped. Daemon logs: target\dev\sluiced.log (and sluiced.err.log).
#
# If a sluiced run by hand is already running, it is used and left alone. An
# installed Sluice service is paused for the session, so you test this code and
# not the installed copy, and it is started again when the GUI exits.

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$pipeName = '\\.\pipe\sluice'
function Test-DaemonUp {
    [System.IO.Directory]::GetFiles('\\.\pipe\') -contains $pipeName
}
# The installed service, running or about to be. Reading this needs no admin.
function Test-ServiceUp {
    $service = Get-Service -Name Sluice -ErrorAction SilentlyContinue
    $service -and $service.Status -ne 'Stopped'
}

$principal = New-Object Security.Principal.WindowsPrincipal(
    [Security.Principal.WindowsIdentity]::GetCurrent())
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Warning 'This terminal is already elevated, so the GUI will be too. Sluice''s GUI is meant to run as a normal user; open a normal terminal for a faithful test.'
}

if ((Test-DaemonUp) -and -not (Test-ServiceUp)) {
    Write-Host 'sluiced is already running; using it.'
} else {
    if (Test-ServiceUp) {
        Write-Host 'Pausing the installed Sluice service. It starts again when you quit.'
    }
    Write-Host 'Building sluiced...'
    cargo build -p sluice-daemon
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

    $target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
    $exe = Join-Path $target 'debug\sluiced.exe'
    $logDir = Join-Path $target 'dev'

    Write-Host 'Starting sluiced (approve the administrator prompt)...'
    $helper = Join-Path $PSScriptRoot 'dev-daemon.ps1'
    try {
        Start-Process -FilePath 'powershell.exe' -Verb RunAs -WindowStyle Hidden -ArgumentList @(
            '-NoProfile', '-ExecutionPolicy', 'Bypass',
            '-File', "`"$helper`"",
            '-Exe', "`"$exe`"",
            '-ParentPid', $PID,
            '-LogDir', "`"$logDir`""
        )
    } catch {
        throw 'The administrator prompt was declined, so sluiced did not start.'
    }

    $deadline = (Get-Date).AddSeconds(60)
    # While the service is up, the pipe is its own, not the one to wait for.
    while ((Test-ServiceUp) -or -not (Test-DaemonUp)) {
        if ((Get-Date) -gt $deadline) {
            $log = Join-Path $logDir 'sluiced.err.log'
            if (Test-Path $log) { Get-Content $log -Tail 20 | Write-Host }
            throw "sluiced did not come up within 60 seconds. Logs: $logDir"
        }
        Start-Sleep -Milliseconds 500
    }
    Write-Host 'sluiced is running.'
}

pnpm app:dev
