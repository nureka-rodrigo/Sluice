# Installs, upgrades, refuses a downgrade of, and uninstalls Sluice with the
# NSIS setup files, silently, against the real Windows Service Control Manager.
#
#   scripts\installer-check.ps1 -OldSetup <setup.exe> -NewSetup <setup.exe> [-Force]
#
# -NewSetup must have a higher version than -OldSetup. Run it from an
# administrator terminal. It prints one PASS or FAIL line per check and exits
# non-zero if any check failed. CI runs it on every pull request.
#
# It never deletes history.db. If a Sluice service or a Sluice folder in
# Program Files already exists it stops without touching anything, unless
# -Force is given, because it would install over and then uninstall that copy.

param(
    [Parameter(Mandatory = $true)][string]$OldSetup,
    [Parameter(Mandatory = $true)][string]$NewSetup,
    [switch]$Force
)

$ErrorActionPreference = 'Stop'

$ServiceName = 'Sluice'
$InstallDir = Join-Path $env:ProgramFiles 'Sluice'
$DataDir = Join-Path $env:ProgramData 'Sluice'
$History = Join-Path $DataDir 'history.db'
$Shortcut = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Sluice.lnk'
$UninstallKey = 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Sluice'

$principal = New-Object Security.Principal.WindowsPrincipal(
    [Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Host 'This check installs a service, so it needs an administrator terminal.'
    exit 3
}

foreach ($setup in @($OldSetup, $NewSetup)) {
    if (-not (Test-Path -LiteralPath $setup)) {
        Write-Host "Cannot find the setup file $setup."
        exit 2
    }
}

function Get-Sluice {
    Get-CimInstance -ClassName Win32_Service -Filter "Name='$ServiceName'" -ErrorAction SilentlyContinue
}

if (-not $Force) {
    if ((Get-Sluice) -or (Test-Path -LiteralPath $InstallDir)) {
        Write-Host 'Sluice is already installed on this machine. This check would install over it and then uninstall it. Run it on a clean machine, or pass -Force if that is what you want.'
        exit 3
    }
}

$failures = 0

function Check([string]$Name, [scriptblock]$Test) {
    try {
        $reason = & $Test
        if ($reason) {
            Write-Host "FAIL $Name`: $reason"
            $script:failures++
        } else {
            Write-Host "PASS $Name"
        }
    } catch {
        Write-Host "FAIL $Name`: $($_.Exception.Message)"
        $script:failures++
    }
}

# Wait up to $Seconds for $Condition to be true.
function Wait-Until([scriptblock]$Condition, [int]$Seconds) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        if (& $Condition) { return $true }
        Start-Sleep -Milliseconds 500
    }
    return [bool](& $Condition)
}

# Run a setup file and return its exit code. $Extra goes after /S, so /D=
# can be last and unquoted as NSIS needs.
function Invoke-Setup([string]$Path, [string]$Extra = '') {
    $arguments = ('/S ' + $Extra).Trim()
    $process = Start-Process -FilePath $Path -ArgumentList $arguments -Wait -PassThru
    return $process.ExitCode
}

# Whether the daemon accepts a connection on its pipe. Listing \\.\pipe\ throws
# in Windows PowerShell 5.1 when another process has an odd pipe name.
function Pipe-Up {
    $client = New-Object System.IO.Pipes.NamedPipeClientStream('.', 'sluice', [System.IO.Pipes.PipeDirection]::InOut)
    try {
        $client.Connect(2000)
        return $true
    } catch {
        return $false
    } finally {
        $client.Dispose()
    }
}

# The version in a setup file's name, Sluice_<version>_x64-setup.exe.
function Get-SetupVersion([string]$Path) {
    if ((Split-Path -Leaf $Path) -match '^Sluice_(\d+\.\d+\.\d+)_x64-setup\.exe$') { return $Matches[1] }
    return $null
}

# 1. A folder outside Program Files is refused, with nothing installed.
$badDir = Join-Path $env:SystemDrive 'SluiceInstallerCheckBad'
Check 'a folder outside Program Files is refused' {
    $code = Invoke-Setup $OldSetup "/D=$badDir"
    if ($code -eq 0) { return 'the setup exited 0' }
    if (Get-Sluice) { return 'a service was registered' }
    if (Test-Path -LiteralPath (Join-Path $badDir 'sluiced.exe')) { return 'files were copied' }
    return $null
}

# 2. Install the old version.
$installed = $false
Check 'install' {
    $code = Invoke-Setup $OldSetup
    if ($code -ne 0) { return "the setup exited $code" }
    $script:installed = $true
    if (-not (Wait-Until { (Get-Sluice).State -eq 'Running' } 60)) { return 'the service is not running' }
    $service = Get-Sluice
    if ($service.StartMode -ne 'Auto') { return "the start mode is $($service.StartMode), not Auto" }
    foreach ($file in 'sluice-app.exe', 'sluiced.exe', 'sluice.exe', 'THIRD-PARTY-NOTICES.md') {
        if (-not (Test-Path -LiteralPath (Join-Path $InstallDir $file))) { return "$file is missing from $InstallDir" }
    }
    if (-not (Test-Path -LiteralPath $Shortcut)) { return 'the Start menu shortcut is missing' }
    $name = (Get-ItemProperty -LiteralPath $UninstallKey -ErrorAction SilentlyContinue).DisplayName
    if ($name -ne 'Sluice') { return 'the Installed apps entry is missing' }
    if (-not (Wait-Until { Pipe-Up } 30)) { return 'the daemon does not answer on its pipe' }
    if (-not (Wait-Until { Test-Path -LiteralPath $History } 30)) { return 'history.db was not created' }
    return $null
}

# A block on curl.exe, to follow Sluice's firewall rules through the rest.
$Curl = Join-Path $env:SystemRoot 'System32\curl.exe'
function Invoke-Limit([string]$Verb, [string]$Path = $Curl, [string[]]$More = @()) {
    # Out-Host: a check's output is its failure reason.
    & (Join-Path $InstallDir 'sluiced.exe') limit $Verb $Path @More | Out-Host
    return $LASTEXITCODE
}
# Wait for $Count Sluice rules for curl.exe: one out and one in when blocked.
function Wait-CurlRules([int]$Count) {
    Wait-Until {
        @(Get-NetFirewallRule -Group 'Sluice' -ErrorAction SilentlyContinue |
                Where-Object DisplayName -like '*\curl.exe').Count -eq $Count
    } 30
}

# Whether curl.exe gets an answer from a public site.
function Test-CurlOnline {
    & $Curl --silent --output NUL --max-time 20 https://example.com | Out-Host
    return $LASTEXITCODE -eq 0
}

Check 'a block adds two firewall rules and cuts curl.exe off' {
    if (-not $installed) { return 'skipped, the install failed' }
    if (-not (Test-CurlOnline)) { return 'curl.exe is offline before any block' }
    $code = Invoke-Limit 'block'
    if ($code -ne 0) { return "sluiced limit block exited $code" }
    if (-not (Wait-CurlRules 2)) { return 'curl.exe does not have 2 rules' }
    if (Test-CurlOnline) { return 'curl.exe still gets through' }
    return $null
}

# An upload cap on a copy of curl.exe, so the block above stays out of its way.
# Not under TEMP, whose path Windows may spell the short way.
$CapDir = Join-Path $env:SystemDrive 'SluiceInstallerCheckCap'
$Capped = Join-Path $CapDir 'slcurl.exe'
$Blank = Join-Path $CapDir 'blank.bin'
New-Item -ItemType Directory -Force -Path $CapDir | Out-Null
Copy-Item -LiteralPath $Curl -Destination $Capped -Force
[IO.File]::WriteAllBytes($Blank, (New-Object byte[] 1MB))

# Seconds it takes the copy to upload 1 MB of zero bytes, or $null when the
# upload fails.
function Measure-Upload {
    $seconds = & $Capped --silent --output NUL --max-time 60 --write-out '%{time_total}' --data-binary "@$Blank" https://speed.cloudflare.com/__up
    if ($LASTEXITCODE -ne 0) {
        Write-Host "the upload failed with code $LASTEXITCODE"
        return $null
    }
    return [double]::Parse($seconds, [Globalization.CultureInfo]::InvariantCulture)
}

# Upload until one takes a time that passes $Test, for up to $Seconds. The far
# end is a public server that is now and then very slow from a CI runner, so one
# upload says nothing about Sluice. A failed upload never passes.
function Wait-Upload([scriptblock]$Test, [int]$Seconds) {
    Wait-Until {
        $script:uploadTime = Measure-Upload
        $null -ne $script:uploadTime -and (& $Test $script:uploadTime)
    } $Seconds
}

# Wait for $Count Sluice caps on the copy.
function Wait-Caps([int]$Count) {
    Wait-Until {
        @(Get-NetQosPolicy -ErrorAction SilentlyContinue |
                Where-Object { $_.Name -like 'Sluice cap *' -and $_.AppPathNameMatchCondition -like '*\slcurl.exe' }).Count -eq $Count
    } 30
}

# At 1 Mbps the upload takes about 8 s. The service spells the path in lower
# case, so this also shows that such a cap matches.
Check 'a cap slows an upload' {
    if (-not $installed) { return 'skipped, the install failed' }
    $fast = Wait-Upload { param($time) $time -lt 5 } 180
    $before = $script:uploadTime
    # Set the cap even without a fast upload, as the later checks need it.
    $code = Invoke-Limit 'cap' $Capped '125000'
    if ($code -ne 0) { return "sluiced limit cap exited $code" }
    if (-not (Wait-Caps 1)) { return 'there is no policy for the cap' }
    if (-not $fast) { return "no upload finished under 5 s before the cap, the last time was '$before'" }
    if (-not (Wait-Upload { param($time) $time -ge 5 } 90)) { return 'the upload is not slowed' }
    return $null
}

# Start the app in the tray, as at sign-in, so the upgrade and the uninstall
# below are run with it running.
function Start-Tray {
    $app = Start-Process -FilePath (Join-Path $InstallDir 'sluice-app.exe') -ArgumentList '--tray' -PassThru
    Start-Sleep -Seconds 5
    if ($app.HasExited) { throw "the app in the tray left at once with code $($app.ExitCode)" }
    return $app
}

# 3. Upgrade to the new version: the service runs again and history stays.
$pidBefore = $null
$sizeBefore = 0
if ($installed) {
    $pidBefore = (Get-Sluice).ProcessId
    $sizeBefore = (Get-Item -LiteralPath $History -ErrorAction SilentlyContinue).Length
}
Check 'upgrade keeps the history and runs the service again' {
    if (-not $installed) { return 'skipped, the install failed' }
    $app = Start-Tray
    $code = Invoke-Setup $NewSetup
    if ($code -ne 0) { return "the setup exited $code" }
    if (-not (Wait-Until { $app.HasExited } 30)) { return 'the old app is still running' }
    if (-not (Wait-Until { (Get-Sluice).State -eq 'Running' } 60)) { return 'the service is not running' }
    $script:pidAfter = (Get-Sluice).ProcessId
    if ($script:pidAfter -eq $pidBefore) { return 'the service process did not change, so it was not restarted' }
    if (-not (Test-Path -LiteralPath $History)) { return 'history.db is gone' }
    if ((Get-Item -LiteralPath $History).Length -lt $sizeBefore) { return 'history.db got smaller' }
    # The new setup really ran: its registry entry carries its version.
    $newVersion = Get-SetupVersion $NewSetup
    if (-not $newVersion) { return "cannot read the version from the file name $NewSetup" }
    $shown = (Get-ItemProperty -LiteralPath $UninstallKey -ErrorAction SilentlyContinue).DisplayVersion
    if ($shown -ne $newVersion) { return "the Installed apps entry says version $shown, not $newVersion" }
    if (-not (Wait-CurlRules 2)) { return 'the block on curl.exe did not survive the upgrade' }
    if (-not (Wait-Caps 1)) { return 'the cap did not survive the upgrade' }
    return $null
}

# 4. Installing the old version over the new one is refused.
Check 'a downgrade is refused and the newer version keeps running' {
    if (-not $installed) { return 'skipped, the install failed' }
    $code = Invoke-Setup $OldSetup
    if ($code -eq 0) { return 'the setup exited 0' }
    if ((Get-Sluice).State -ne 'Running') { return 'the service is not running' }
    if ((Get-Sluice).ProcessId -ne $script:pidAfter) { return 'the service was restarted' }
    return $null
}

# 5. Uninstall: the service and files go, the history stays.
Check 'uninstall removes the service and keeps the history' {
    if (-not $installed) { return 'skipped, the install failed' }
    $uninstaller = Join-Path $InstallDir 'uninstall.exe'
    if (-not (Test-Path -LiteralPath $uninstaller)) { return 'uninstall.exe is missing' }
    $app = Start-Tray
    # The NSIS uninstaller copies itself and returns early, so wait for the result.
    Start-Process -FilePath $uninstaller -ArgumentList '/S' -Wait | Out-Null
    if (-not (Wait-Until { $app.HasExited } 30)) { return 'the app is still running' }
    if (-not (Wait-Until { -not (Get-Sluice) } 60)) { return 'the service is still registered' }
    if (-not (Wait-Until { -not (Test-Path -LiteralPath (Join-Path $InstallDir 'sluiced.exe')) } 30)) { return 'sluiced.exe is still there' }
    if (Test-Path -LiteralPath (Join-Path $InstallDir 'sluice-app.exe')) { return 'sluice-app.exe is still there' }
    # The uninstaller removes the shortcut and the registry entry after the files.
    if (-not (Wait-Until { -not (Test-Path -LiteralPath $Shortcut) } 30)) { return 'the Start menu shortcut is still there' }
    if (-not (Wait-Until { -not (Test-Path -LiteralPath $UninstallKey) } 30)) { return 'the Installed apps entry is still there' }
    if (-not (Test-Path -LiteralPath $History)) { return 'history.db was deleted' }
    if (-not (Wait-CurlRules 0)) { return 'firewall rules are still there' }
    if (-not (Wait-Caps 0)) { return 'the upload cap is still there' }
    return $null
}

# 6. A reinstall brings the block and the cap back from the history. Lifting
# them leaves the history as it was found.
Check 'a reinstall restores the limits and uninstall leaves no rules' {
    if (-not $installed) { return 'skipped, the install failed' }
    $code = Invoke-Setup $NewSetup
    if ($code -ne 0) { return "the setup exited $code" }
    if (-not (Wait-CurlRules 2)) { return 'the block did not come back' }
    if (-not (Wait-Until { Pipe-Up } 30)) { return 'the daemon does not answer on its pipe' }
    $code = Invoke-Limit 'unblock'
    if ($code -ne 0) { return "sluiced limit unblock exited $code" }
    if (-not (Wait-CurlRules 0)) { return 'curl.exe still has rules after unblocking' }
    if (-not (Test-CurlOnline)) { return 'curl.exe is still offline after unblocking' }
    if (-not (Wait-Caps 1)) { return 'the cap did not come back' }
    $code = Invoke-Limit 'uncap' $Capped
    if ($code -ne 0) { return "sluiced limit uncap exited $code" }
    if (-not (Wait-Caps 0)) { return 'the policy is still there after lifting the cap' }
    if (-not (Wait-Upload { param($time) $time -lt 5 } 180)) { return 'the upload is still slow after lifting the cap' }
    Start-Process -FilePath (Join-Path $InstallDir 'uninstall.exe') -ArgumentList '/S' -Wait | Out-Null
    if (-not (Wait-Until { -not (Get-Sluice) } 60)) { return 'the service is still registered' }
    if (-not (Wait-Until { -not (Test-Path -LiteralPath (Join-Path $InstallDir 'sluiced.exe')) } 30)) { return 'sluiced.exe is still there' }
    return $null
}

Remove-Item -LiteralPath $CapDir -Recurse -Force -ErrorAction SilentlyContinue

if ($failures -gt 0) {
    Write-Host ''
    Write-Host "$failures check(s) failed. The machine is left as it is."
    Write-Host "To remove a leftover service, run `"$InstallDir\sluiced.exe`" uninstall from an administrator terminal."
    exit 1
}
Write-Host 'All installer checks passed.'
exit 0
