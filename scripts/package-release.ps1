# Makes the files a release carries: the NSIS setup file, a portable ZIP and
# SHA256SUMS.txt, all in target\release\dist, and checks what it made.
#
#   scripts\package-release.ps1 [-Version x.y.z] [-SkipBuild] [-VerifyOnly]
#
# -Version     Defaults to the version in tauri.conf.json. Passed on to
#              build-installer.ps1 only when it is given.
# -SkipBuild   Does not run build-installer.ps1. It expects the setup file in
#              target\release\bundle\nsis and the three exes in target\release
#              to come from the same build, so the ZIP and the setup file match.
# -VerifyOnly  Only runs the checks against what is already in dist.
#
# The last line printed is the dist folder. Any failed check stops the script
# with a message and a non-zero exit code, so a stale, truncated or tampered
# file is never shipped.

param(
    [string]$Version = '',
    [switch]$SkipBuild,
    [switch]$VerifyOnly
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
Add-Type -AssemblyName System.IO.Compression.FileSystem

$config = Get-Content -Raw -LiteralPath (Join-Path $root 'app\src-tauri\tauri.conf.json') | ConvertFrom-Json
if (-not $Version) { $Version = $config.version }

$release = Join-Path $root 'target\release'
$dist = Join-Path $release 'dist'
$setupName = "Sluice_${Version}_x64-setup.exe"
$zipName = "Sluice_${Version}_x64-portable.zip"
$sumsName = 'SHA256SUMS.txt'
$webView2Link = 'https://developer.microsoft.com/microsoft-edge/webview2/'
$expectedEntries = @('sluice-app.exe', 'sluiced.exe', 'sluice.exe', 'THIRD-PARTY-NOTICES.md', 'LICENSE', 'README.txt')

function Fail([string]$Message) { throw "Release check failed: $Message" }

# Lowercase SHA-256 of a file. Uses .NET directly because Get-FileHash does not
# autoload in every Windows PowerShell setup.
function Get-Sha256([string]$Path) {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $stream = [System.IO.File]::OpenRead($Path)
    try {
        return ([System.BitConverter]::ToString($sha.ComputeHash($stream)) -replace '-', '').ToLowerInvariant()
    } finally {
        $stream.Dispose()
        $sha.Dispose()
    }
}

# Checks dist: the files exist, the ZIP holds exactly the expected entries and
# nothing empty, and SHA256SUMS.txt lists exactly the setup file and the ZIP
# with the hashes of the files that are there now.
function Test-Dist {
    foreach ($name in $setupName, $zipName, $sumsName) {
        if (-not (Test-Path -LiteralPath (Join-Path $dist $name))) { Fail "$name is missing from $dist." }
    }

    $archive = [System.IO.Compression.ZipFile]::OpenRead((Join-Path $dist $zipName))
    try {
        $names = @($archive.Entries | ForEach-Object { $_.FullName })
        $unexpected = @($names | Where-Object { $expectedEntries -cnotcontains $_ })
        $missing = @($expectedEntries | Where-Object { $names -cnotcontains $_ })
        if ($unexpected.Count -gt 0) { Fail "$zipName holds unexpected entries: $($unexpected -join ', ')." }
        if ($missing.Count -gt 0) { Fail "$zipName is missing entries: $($missing -join ', ')." }
        $readmeEntry = $archive.GetEntry('README.txt')
        $reader = New-Object System.IO.StreamReader($readmeEntry.Open())
        try { $readmeText = $reader.ReadToEnd() } finally { $reader.Dispose() }
        if (-not $readmeText.Contains($webView2Link)) { Fail "README.txt in $zipName does not link the WebView2 download page." }
        foreach ($entry in $archive.Entries) {
            if ($entry.Length -le 0) { Fail "$($entry.FullName) in $zipName is empty." }
            if ($entry.FullName -like '*.exe') {
                $stream = $entry.Open()
                try {
                    $head = New-Object byte[] 2
                    [void]$stream.Read($head, 0, 2)
                } finally { $stream.Dispose() }
                if ($head[0] -ne 0x4D -or $head[1] -ne 0x5A) { Fail "$($entry.FullName) in $zipName is not a Windows executable." }
            }
        }
    } finally { $archive.Dispose() }

    $bytes = [System.IO.File]::ReadAllBytes((Join-Path $dist $sumsName))
    if ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) {
        Fail "$sumsName starts with a byte order mark."
    }
    $text = [System.Text.Encoding]::UTF8.GetString($bytes)
    if ($text.Contains("`r")) { Fail "$sumsName has carriage returns. It must use LF line endings." }
    if (-not $text.EndsWith("`n")) { Fail "$sumsName does not end with a newline." }
    $lines = @($text.TrimEnd("`n").Split("`n"))
    if ($lines.Count -ne 2) { Fail "$sumsName has $($lines.Count) lines, expected 2." }
    $listed = @()
    foreach ($line in $lines) {
        if ($line -cnotmatch '^([0-9a-f]{64})  (\S+)$') { Fail "$sumsName has a malformed line: $line" }
        $hash = $Matches[1]
        $file = $Matches[2]
        $listed += $file
        $path = Join-Path $dist $file
        if (-not (Test-Path -LiteralPath $path)) { Fail "$sumsName lists $file, which is not in $dist." }
        $actual = Get-Sha256 $path
        if ($actual -ne $hash) { Fail "The hash of $file does not match $sumsName." }
    }
    foreach ($name in $setupName, $zipName) {
        if ($listed -cnotcontains $name) { Fail "$sumsName does not list $name." }
    }
}

if (-not $VerifyOnly) {
    if (-not $SkipBuild) {
        $buildArguments = @()
        if ($PSBoundParameters.ContainsKey('Version')) { $buildArguments += @('-Version', $Version) }
        & (Join-Path $PSScriptRoot 'build-installer.ps1') @buildArguments | Out-Host
    }

    $setup = Join-Path $release "bundle\nsis\$setupName"
    if (-not (Test-Path -LiteralPath $setup)) {
        throw "The setup file is missing: $setup. Run without -SkipBuild, or build version $Version first."
    }
    foreach ($exe in 'sluice-app.exe', 'sluiced.exe', 'sluice.exe') {
        if (-not (Test-Path -LiteralPath (Join-Path $release $exe))) {
            throw "$exe is missing from $release. Run without -SkipBuild."
        }
    }

    if (Test-Path -LiteralPath $dist) { Remove-Item -LiteralPath $dist -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $dist | Out-Null

    $stage = Join-Path ([System.IO.Path]::GetTempPath()) ("sluice-portable-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    try {
        foreach ($exe in 'sluice-app.exe', 'sluiced.exe', 'sluice.exe') {
            Copy-Item -LiteralPath (Join-Path $release $exe) -Destination $stage
        }
        Copy-Item -LiteralPath (Join-Path $root 'app\THIRD-PARTY-NOTICES.md') -Destination $stage
        Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination $stage

        $readme = @(
            'Sluice, portable.',
            '',
            'Sluice needs the Microsoft Edge WebView2 runtime. Windows 11 includes it.',
            "On Windows 10, install it first from $webView2Link",
            'Start sluice-app.exe. When it offers to set up the background service, accept the one administrator prompt.',
            'Use either this ZIP or the installer, not both, because both put the service in C:\Program Files\Sluice.',
            '',
            'Source and licence: https://github.com/nureka-rodrigo/Sluice'
        ) -join "`r`n"
        [System.IO.File]::WriteAllText((Join-Path $stage 'README.txt'), $readme + "`r`n", (New-Object System.Text.UTF8Encoding($false)))

        Compress-Archive -Path (Join-Path $stage '*') -DestinationPath (Join-Path $dist $zipName) -Force
    } finally {
        Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
    }

    Copy-Item -LiteralPath $setup -Destination (Join-Path $dist $setupName)

    $sums = ''
    foreach ($name in $setupName, $zipName) {
        $hash = Get-Sha256 (Join-Path $dist $name)
        $sums += "$hash  $name`n"
    }
    [System.IO.File]::WriteAllText((Join-Path $dist $sumsName), $sums, (New-Object System.Text.UTF8Encoding($false)))
}

Test-Dist
Write-Output $dist
