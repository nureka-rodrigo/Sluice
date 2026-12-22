# The elevated half of scripts/dev.ps1. Not meant to be run by hand.
#
# Runs sluiced, then stops it as soon as the process that started this script
# (the dev script) is gone. The stop is a Ctrl+C, so sluiced saves the minute
# in progress; it is killed only if it ignores that.
#
# An installed Sluice service holds the same pipe, so it is stopped first and
# started again once the dev script is gone.

param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][int]$ParentPid,
    [Parameter(Mandatory)][string]$LogDir
)

$ErrorActionPreference = 'Stop'

Add-Type -Namespace Sluice -Name Console -MemberDefinition @'
[DllImport("kernel32.dll", SetLastError = true)] public static extern bool FreeConsole();
[DllImport("kernel32.dll", SetLastError = true)] public static extern bool AttachConsole(uint pid);
[DllImport("kernel32.dll", SetLastError = true)] public static extern bool SetConsoleCtrlHandler(IntPtr handler, bool add);
[DllImport("kernel32.dll", SetLastError = true)] public static extern bool GenerateConsoleCtrlEvent(uint ctrlEvent, uint group);
'@

New-Item -ItemType Directory -Force -Path $LogDir | Out-Null
$out = Join-Path $LogDir 'sluiced.log'
$err = Join-Path $LogDir 'sluiced.err.log'

# Hold a handle on the parent now: a process id can be reused, a handle cannot.
$parent = [System.Diagnostics.Process]::GetProcessById($ParentPid)

$paused = $false
# More than one go: Windows may be restarting a service that failed, and it can
# take the pipe back before sluiced has it.
for ($try = 1; $try -le 3; $try++) {
    $service = Get-Service -Name Sluice -ErrorAction SilentlyContinue
    if ($service -and $service.Status -ne 'Stopped') {
        Stop-Service -Name Sluice -Force
        $paused = $true
    }
    $daemon = Start-Process -FilePath $Exe -PassThru -WindowStyle Hidden `
        -RedirectStandardOutput $out -RedirectStandardError $err
    if (-not $daemon.WaitForExit(2000)) { break }
}

while (-not $daemon.HasExited -and -not $parent.HasExited) {
    Start-Sleep -Milliseconds 500
}

if (-not $daemon.HasExited) {
    # Send Ctrl+C to the daemon's console. This process ignores it first.
    [void][Sluice.Console]::FreeConsole()
    if ([Sluice.Console]::AttachConsole([uint32]$daemon.Id)) {
        [void][Sluice.Console]::SetConsoleCtrlHandler([IntPtr]::Zero, $true)
        [void][Sluice.Console]::GenerateConsoleCtrlEvent(0, 0)
        [void][Sluice.Console]::FreeConsole()
    }
    if (-not $daemon.WaitForExit(8000)) {
        Stop-Process -Id $daemon.Id -Force
    }
}

if ($paused) {
    # Not before the GUI is closed, so it never moves to the installed copy
    # while you work.
    $parent.WaitForExit()
    Start-Service -Name Sluice
}
