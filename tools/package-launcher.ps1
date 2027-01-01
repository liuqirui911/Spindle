[CmdletBinding()]
param(
    [string]$Version = '',
    [string]$PackageName = '',
    [string]$LauncherExe = '',
    [switch]$SkipZipVerify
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
    throw 'could not determine launcher version; pass -Version explicitly.'
}
if ([string]::IsNullOrWhiteSpace($PackageName)) {
    $PackageName = 'Spindle-Launcher-' + $Version + '-win64'
}
if ([string]::IsNullOrWhiteSpace($LauncherExe)) {
    $LauncherExe = Join-Path $RepoRoot 'src\Spindle.Launcher\src-tauri\target\release\spindle-launcher.exe'
}

$ShareRoot = Join-Path $RepoRoot 'build\share'
$StageDir = Join-Path $ShareRoot $PackageName
$ZipPath = Join-Path $ShareRoot ($PackageName + '.zip')
$ZipShaPath = $ZipPath + '.sha256'
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

function Get-FileSha256 {
    param([string]$Path)
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256 -ErrorAction Stop).Hash
}

function Write-Utf8Text {
    param([string]$Path, [string]$Text)
    [IO.File]::WriteAllText($Path, $Text, $Utf8NoBom)
}

function Assert-NoPrivateResearch {
    param([string]$Root, [string]$Label)
    $leaks = @(Get-ChildItem -LiteralPath $Root -Recurse -Force | Where-Object {
        $relative = $_.FullName.Substring($Root.Length + 1)
        ($relative -match '(^|[\\/])research([\\/]|$)') -or ($relative -match '(^|[\\/])(AGENTS|CLAUDE|GEMINI)\.md$|(^|[\\/])\.(cursorrules|windsurfrules|clinerules)$|(^|[\\/])copilot-instructions\.md$')
    })
    if ($leaks.Count -gt 0) {
        $list = ($leaks | ForEach-Object { $_.FullName.Substring($Root.Length + 1) }) -join ', '
        throw ('private research or AI guidance material must never enter ' + $Label + ': ' + $list)
    }
}

function Assert-NoBuildOrRuntimeArtifacts {
    param([string]$Root)
    $bad = @(Get-ChildItem -LiteralPath $Root -Recurse -File -Force | Where-Object {
        $relative = $_.FullName.Substring($Root.Length + 1)
        ($_.Extension -match '^\.(pdb|ilk|obj|lib|exp|log)$') -or
        ($_.Name -match '^(SpindleRuntime\.dll|SpindleInjector\.exe|SpindleAdapter\.Genshin\.dll|SpindleLauncher\.exe)$') -or
        ($relative -match '(^|[\\/])mods[\\/]') -or
        ($_.Name -match '^spindle\.(mod|ui)\.json$')
    })
    if ($bad.Count -gt 0) {
        $list = ($bad | ForEach-Object { $_.FullName.Substring($Root.Length + 1) }) -join ', '
        throw ('unexpected build/runtime/mod artifact in MIT-only launcher staging: ' + $list)
    }
}

if (-not (Test-Path -LiteralPath $LauncherExe -PathType Leaf)) {
    throw ('missing Release Spindle Launcher executable: ' + $LauncherExe + '; run pnpm tauri build --no-bundle first.')
}
$LicensePath = Join-Path $RepoRoot 'LICENSE'
if (-not (Test-Path -LiteralPath $LicensePath -PathType Leaf)) {
    throw ('missing MIT LICENSE file: ' + $LicensePath)
}

if (-not (Test-Path -LiteralPath $ShareRoot)) {
    New-Item -ItemType Directory -Force -Path $ShareRoot | Out-Null
}
if (Test-Path -LiteralPath $StageDir) {
    Remove-Item -LiteralPath $StageDir -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

Copy-Item -LiteralPath $LauncherExe -Destination (Join-Path $StageDir 'Spindle.exe') -Force
Copy-Item -LiteralPath $LicensePath -Destination (Join-Path $StageDir 'LICENSE') -Force

$launcherInfo = Get-Item -LiteralPath (Join-Path $StageDir 'Spindle.exe')
$launcherHash = (Get-FileSha256 (Join-Path $StageDir 'Spindle.exe')).ToLowerInvariant()
$builtAt = $launcherInfo.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss')
$packagedAt = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss')

$readmeText = @(
    'Spindle Launcher (Standalone, MIT License)'
    '=========================================='
    ''
    'Quick start:'
    '  1. Extract this archive to a writable directory (for example D:\Spindle).'
    '  2. Run Spindle.exe.'
    '  3. Launcher settings, accounts, logs, and mod configs are stored under:'
    '       %APPDATA%\SpindleLauncher'
    '  4. Spindle Runtime (GNU AGPL v3.0) is distributed separately under GitHub'
    '     Release tags matching runtime-v*. Neither Launcher nor Runtime releases'
    '     bundle any mods. On first use, download Runtime from Settings -> Managed'
    '     Runtime (installed into .\runtime\), then install mods from the built-in'
    '     Mod Market (Spindle-Genshin/Spindle-Mods) as needed.'
    ''
    'System requirements:'
    '  - Windows 10 / 11 (64-bit x64)'
    '  - Microsoft Edge WebView2 Runtime'
    ''
    'License:'
    '  - This standalone launcher package is licensed under the MIT License (see LICENSE).'
    '  - Spindle Runtime is licensed separately under GNU AGPL v3.0.'
) -join [Environment]::NewLine
Write-Utf8Text -Path (Join-Path $StageDir 'README.txt') -Text ($readmeText + [Environment]::NewLine)

$versionText = @(
    'Spindle Launcher standalone release package'
    'Package: ' + $PackageName
    'Version: ' + $Version
    'License: MIT'
    'Binary: Spindle.exe'
    'Binary Size: ' + $launcherInfo.Length + ' bytes'
    'Binary SHA256: ' + $launcherHash
    'Config Storage: %APPDATA%\SpindleLauncher'
    'Companion Runtime: downloaded separately from runtime-v* GitHub Releases into .\runtime\'
    'Built: ' + $builtAt
    'Packaged: ' + $packagedAt
) -join [Environment]::NewLine
Write-Utf8Text -Path (Join-Path $StageDir 'VERSION.txt') -Text ($versionText + [Environment]::NewLine)

# Guard against private research leaks, stray build logs, or bundled AGPL runtime binaries.
Assert-NoPrivateResearch -Root $StageDir -Label 'launcher staging'
Assert-NoBuildOrRuntimeArtifacts -Root $StageDir

$sumsPath = Join-Path $StageDir 'SHA256SUMS.txt'
$stagedFiles = Get-ChildItem -LiteralPath $StageDir -Recurse -File |
    Where-Object { $_.Name -ne 'SHA256SUMS.txt' } |
    Sort-Object { $_.FullName.Substring($StageDir.Length + 1) }
$sumLines = New-Object System.Collections.Generic.List[string]
foreach ($file in $stagedFiles) {
    $rel = $file.FullName.Substring($StageDir.Length + 1)
    $sumLines.Add((Get-FileSha256 $file.FullName) + ' *' + $rel)
}
[IO.File]::WriteAllLines($sumsPath, $sumLines.ToArray(), $Utf8NoBom)

if (Test-Path -LiteralPath $ZipPath) { Remove-Item -LiteralPath $ZipPath -Force }
[IO.Compression.ZipFile]::CreateFromDirectory($StageDir, $ZipPath, [IO.Compression.CompressionLevel]::Optimal, $true)
$zipInspect = [IO.Compression.ZipFile]::OpenRead($ZipPath)
try {
    $zipLeaks = @($zipInspect.Entries | Where-Object { ($_.FullName -match '(^|[\\/])research([\\/]|$)') -or ($_.FullName -match '(^|[\\/])(AGENTS|CLAUDE|GEMINI)\.md$|(^|[\\/])\.(cursorrules|windsurfrules|clinerules)$|(^|[\\/])copilot-instructions\.md$') })
    if ($zipLeaks.Count -gt 0) {
        $list = ($zipLeaks | ForEach-Object { $_.FullName }) -join ', '
        Remove-Item -LiteralPath $ZipPath -Force -ErrorAction SilentlyContinue
        throw ('private research or AI guidance material must never enter launcher zip: ' + $list)
    }
    $zipModLeaks = @($zipInspect.Entries | Where-Object {
        ($_.FullName -notmatch '[\\/]$') -and (
            ($_.FullName -match '(^|[\\/])mods[\\/]') -or
            ($_.Name -match '^spindle\.(mod|ui)\.json$')
        )
    })
    if ($zipModLeaks.Count -gt 0) {
        $list = ($zipModLeaks | ForEach-Object { $_.FullName }) -join ', '
        Remove-Item -LiteralPath $ZipPath -Force -ErrorAction SilentlyContinue
        throw ('launcher zip must not bundle any mods: ' + $list)
    }
} finally {
    $zipInspect.Dispose()
}
$zipHash = Get-FileSha256 $ZipPath
Write-Utf8Text -Path $ZipShaPath -Text ($zipHash.ToLowerInvariant() + '  ' + [IO.Path]::GetFileName($ZipPath) + [Environment]::NewLine)

$verifiedExtractCount = 0
if (-not $SkipZipVerify) {
    $extractRoot = Join-Path ([IO.Path]::GetTempPath()) ('spindle-launcher-verify-' + [guid]::NewGuid().ToString('N'))
    try {
        [IO.Compression.ZipFile]::ExtractToDirectory($ZipPath, $extractRoot)
        $extractedPackage = Join-Path $extractRoot $PackageName
        $extractedSums = Join-Path $extractedPackage 'SHA256SUMS.txt'
        if (-not (Test-Path -LiteralPath $extractedSums -PathType Leaf)) {
            throw 'extracted launcher package is missing SHA256SUMS.txt'
        }
        $expected = 0
        foreach ($line in [IO.File]::ReadAllLines($extractedSums)) {
            if ([string]::IsNullOrWhiteSpace($line)) { continue }
            if ($line -notmatch '^([0-9A-Fa-f]{64}) \*(.+)$') { throw ('bad SHA256SUMS line: ' + $line) }
            $expected++
            $hash = $Matches[1]
            $rel = $Matches[2]
            $target = Join-Path $extractedPackage $rel
            if (-not (Test-Path -LiteralPath $target -PathType Leaf)) { throw ('extracted file missing: ' + $rel) }
            $actual = Get-FileSha256 $target
            if ($actual -ine $hash) { throw ('extracted SHA256 mismatch: ' + $rel) }
            $verifiedExtractCount++
        }
        if ($expected -ne $sumLines.Count) {
            throw ('SHA256SUMS line count mismatch: expected ' + $sumLines.Count + ' read ' + $expected)
        }
        $extractedFileCount = @(Get-ChildItem -LiteralPath $extractedPackage -Recurse -File).Count
        if ($extractedFileCount -ne ($sumLines.Count + 1)) {
            throw ('extracted file count mismatch: ' + $extractedFileCount + ' expected ' + ($sumLines.Count + 1))
        }
    } finally {
        if (Test-Path -LiteralPath $extractRoot) { Remove-Item -LiteralPath $extractRoot -Recurse -Force -ErrorAction SilentlyContinue }
    }
}

$zipInfo = Get-Item -LiteralPath $ZipPath
Write-Host ''
Write-Host ('PACKAGE      : ' + $ZipPath)
Write-Host ('SIZE         : ' + $zipInfo.Length + ' bytes (' + [math]::Round($zipInfo.Length / 1MB, 2) + ' MiB)')
Write-Host ('SHA256       : ' + $zipHash.ToLowerInvariant())
Write-Host ('STAGED FILES : ' + $sumLines.Count + ' (+ SHA256SUMS.txt)')
if (-not $SkipZipVerify) {
    Write-Host ('ZIP VERIFY   : extracted SHA256SUMS ' + $verifiedExtractCount + '/' + $sumLines.Count + ' passed')
}
