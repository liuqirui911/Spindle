[CmdletBinding()]
param(
    [string]$Version = '',
    [string]$PackageName = '',
    [string]$InstallerExe = '',
    [string]$LauncherZip = ''
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

$RepoRoot = Split-Path -Parent $PSScriptRoot
$TauriConfigPath = Join-Path $RepoRoot 'src\Spindle.Launcher\src-tauri\tauri.conf.json'
if ([string]::IsNullOrWhiteSpace($Version)) {
    if (-not (Test-Path -LiteralPath $TauriConfigPath -PathType Leaf)) {
        throw ('missing tauri.conf.json: ' + $TauriConfigPath)
    }
    $tauriCfg = Get-Content -LiteralPath $TauriConfigPath -Raw | ConvertFrom-Json
    $Version = [string]$tauriCfg.version
}
if ([string]::IsNullOrWhiteSpace($Version)) {
    throw 'could not determine version; pass -Version explicitly.'
}
$CleanVersion = $Version -replace '^launcher-', '' -replace '^v', ''
if ([string]::IsNullOrWhiteSpace($PackageName)) {
    $PackageName = 'Spindle-Setup-' + $Version + '-win64'
}
if ([string]::IsNullOrWhiteSpace($InstallerExe)) {
    $InstallerExe = Join-Path $RepoRoot 'src\Spindle.Installer\src-tauri\target\release\spindle-installer.exe'
}
if ([string]::IsNullOrWhiteSpace($LauncherZip)) {
    $LauncherZip = Join-Path $RepoRoot ('build\share\Spindle-Launcher-' + $Version + '-win64.zip')
}

if (-not (Test-Path -LiteralPath $InstallerExe -PathType Leaf)) {
    throw ('missing installer stub executable: ' + $InstallerExe)
}
if (-not (Test-Path -LiteralPath $LauncherZip -PathType Leaf)) {
    throw ('missing launcher zip payload: ' + $LauncherZip)
}

function Assert-CleanPayloadZip {
    param([string]$ZipFile)
    $zip = [IO.Compression.ZipFile]::OpenRead($ZipFile)
    try {
        $leaks = @($zip.Entries | Where-Object {
            ($_.FullName -match '(^|[\\/])research([\\/]|$)') -or
            ($_.FullName -match '(^|[\\/])(AGENTS|CLAUDE|GEMINI)\.md$|(^|[\\/])\.(cursorrules|windsurfrules|clinerules)$|(^|[\\/])copilot-instructions\.md$') -or
            (($_.FullName -notmatch '[\\/]$') -and (($_.FullName -match '(^|[\\/])mods[\\/]') -or ($_.Name -match '^spindle\.(mod|ui)\.json$')))
        })
        if ($leaks.Count -gt 0) {
            $list = ($leaks | ForEach-Object { $_.FullName }) -join ', '
            throw ('private research, AI guidance, or bundled mods must never enter installer zip payload: ' + $list)
        }
    } finally {
        $zip.Dispose()
    }
}

Assert-CleanPayloadZip -ZipFile $LauncherZip

$ShareRoot = Join-Path $RepoRoot 'build\share'
if (-not (Test-Path -LiteralPath $ShareRoot)) {
    New-Item -ItemType Directory -Force -Path $ShareRoot | Out-Null
}
$OutExe = Join-Path $ShareRoot ($PackageName + '.exe')
$OutSha = $OutExe + '.sha256'
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

$stubBytes = (Get-Item -LiteralPath $InstallerExe).Length
$payloadBytes = (Get-Item -LiteralPath $LauncherZip).Length
$payloadHashHex = (Get-FileHash -LiteralPath $LauncherZip -Algorithm SHA256).Hash.ToLowerInvariant()
$payloadHashBytes = New-Object byte[] 32
for ($i = 0; $i -lt 32; $i++) {
    $payloadHashBytes[$i] = [Convert]::ToByte($payloadHashHex.Substring($i * 2, 2), 16)
}

# Trailer format (88 bytes, little-endian) matching src/Spindle.Installer/src-tauri/src/payload.rs:
#   [0..8]   magic "SPNDLINS"
#   [8..12]  format version uint32 = 1
#   [12..20] payload_offset uint64
#   [20..28] payload_len uint64
#   [28..60] payload_sha256 byte[32]
#   [60..88] version UTF-8 byte[28] (NUL-padded)
$trailer = New-Object byte[] 88
$magic = [Text.Encoding]::ASCII.GetBytes('SPNDLINS')
[Array]::Copy($magic, 0, $trailer, 0, 8)
[Array]::Copy([BitConverter]::GetBytes([uint32]1), 0, $trailer, 8, 4)
[Array]::Copy([BitConverter]::GetBytes([uint64]$stubBytes), 0, $trailer, 12, 8)
[Array]::Copy([BitConverter]::GetBytes([uint64]$payloadBytes), 0, $trailer, 20, 8)
[Array]::Copy($payloadHashBytes, 0, $trailer, 28, 32)
$verBytes = [Text.Encoding]::UTF8.GetBytes($CleanVersion)
$verLen = [Math]::Min($verBytes.Length, 28)
[Array]::Copy($verBytes, 0, $trailer, 60, $verLen)

$outStream = [IO.File]::Create($OutExe)
try {
    $inStub = [IO.File]::OpenRead($InstallerExe)
    try { $inStub.CopyTo($outStream) } finally { $inStub.Dispose() }
    $inPayload = [IO.File]::OpenRead($LauncherZip)
    try { $inPayload.CopyTo($outStream) } finally { $inPayload.Dispose() }
    $outStream.Write($trailer, 0, $trailer.Length)
} finally {
    $outStream.Dispose()
}

# Verify trailing footer matches expected length, offset, and payload SHA-256.
$finalInfo = Get-Item -LiteralPath $OutExe
$expectedTotal = $stubBytes + $payloadBytes + 88
if ($finalInfo.Length -ne $expectedTotal) {
    Remove-Item -LiteralPath $OutExe -Force -ErrorAction SilentlyContinue
    throw ('offline installer size mismatch: expected=' + $expectedTotal + ' actual=' + $finalInfo.Length)
}

$exeSha = (Get-FileHash -LiteralPath $OutExe -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText($OutSha, ($exeSha + '  ' + [IO.Path]::GetFileName($OutExe) + [Environment]::NewLine), $Utf8NoBom)

Write-Host ''
Write-Host ('INSTALLER    : ' + $OutExe)
Write-Host ('STUB BYTES   : ' + $stubBytes)
Write-Host ('PAYLOAD ZIP  : ' + $LauncherZip + ' (' + $payloadBytes + ' bytes, sha256=' + $payloadHashHex + ')')
Write-Host ('FINAL SIZE   : ' + $finalInfo.Length + ' bytes (' + [math]::Round($finalInfo.Length / 1MB, 2) + ' MiB)')
Write-Host ('FINAL SHA256 : ' + $exeSha)
