[CmdletBinding()]
param(
    [string]$PackageName = 'Spindle-Genshin-7.3.0',
    [string]$GameDir = '',
    [switch]$SkipZipVerify
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

$RepoRoot = Split-Path -Parent $PSScriptRoot
$TemplateDir = Join-Path $PSScriptRoot 'release-template'
$DistDir = Join-Path $RepoRoot 'dist'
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

$requiredDist = @(
    'SpindleLauncher.exe',
    'bin\SpindleInjector.exe',
    'bin\SpindleRuntime.dll',
    'adapters\genshin\SpindleAdapter.Genshin.dll',
    'mappings\genshin\7.3.0\core.json',
    'mappings\genshin\7.3.0\spindle.map',
    'mappings\genshin\7.3.0\spindle.map.sha256',
    'mods\fps_unlock\fps_unlock.dll',
    'mods\fps_unlock\spindle.mod.json',
    'mods\fps_unlock\spindle.ui.json',
    'mods\team_switch_skip\team_switch_skip.dll',
    'mods\team_switch_skip\spindle.mod.json',
    'mods\freecam\freecam.dll',
    'mods\freecam\spindle.mod.json',
    'mods\freecam\spindle.ui.json',
    'mods\unlock\unlock.dll',
    'mods\unlock\spindle.mod.json',
    'mods\unlock\spindle.ui.json'
)
foreach ($rel in $requiredDist) {
    $p = Join-Path $DistDir $rel
    if (-not (Test-Path -LiteralPath $p -PathType Leaf)) {
        throw ("dist is missing " + $rel + "; run the Release build first.")
    }
}

$templateFiles = @(
    'Start-Spindle.ps1',
    'Start-Spindle.cmd',
    'Check-Spindle.cmd',
    'Make-Report.cmd',
    'README.txt',
    'THIRD-PARTY-LICENSES.txt'
)
foreach ($name in $templateFiles) {
    $p = Join-Path $TemplateDir $name
    if (-not (Test-Path -LiteralPath $p -PathType Leaf)) {
        throw ("release template is missing " + $name)
    }
}

$mapPath = Join-Path $DistDir 'mappings\genshin\7.3.0\spindle.map'
$sidecarPath = Join-Path $DistDir 'mappings\genshin\7.3.0\spindle.map.sha256'
$mapHash = Get-FileSha256 $mapPath
$sidecarHash = ((Get-Content -LiteralPath $sidecarPath -Raw).Trim() -split '\s+')[0]
if ($mapHash -ine $sidecarHash) {
    throw ("spindle.map SHA256 does not match sidecar: actual=" + $mapHash + " sidecar=" + $sidecarHash)
}

if (-not (Test-Path -LiteralPath $ShareRoot)) {
    New-Item -ItemType Directory -Force -Path $ShareRoot | Out-Null
}
if (Test-Path -LiteralPath $StageDir) {
    Remove-Item -LiteralPath $StageDir -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

foreach ($dir in @('bin', 'adapters', 'mappings')) {
    Copy-Item -LiteralPath (Join-Path $DistDir $dir) -Destination (Join-Path $StageDir $dir) -Recurse -Force
}
Copy-Item -LiteralPath (Join-Path $DistDir 'SpindleLauncher.exe') -Destination (Join-Path $StageDir 'SpindleLauncher.exe') -Force
# Copy only the mods that belong to the release so stale dist folders never leak into the package.
$modsStage = Join-Path $StageDir 'mods'
New-Item -ItemType Directory -Force -Path $modsStage | Out-Null
foreach ($mod in @('fps_unlock', 'team_switch_skip', 'freecam', 'unlock')) {
    Copy-Item -LiteralPath (Join-Path $DistDir ('mods\' + $mod)) -Destination (Join-Path $modsStage $mod) -Recurse -Force
}
foreach ($name in $templateFiles) {
    Copy-Item -LiteralPath (Join-Path $TemplateDir $name) -Destination (Join-Path $StageDir $name) -Force
}
Copy-Item -LiteralPath (Join-Path $TemplateDir 'config') -Destination (Join-Path $StageDir 'config') -Recurse -Force
foreach ($dir in @('logs', 'out', 'reports')) {
    New-Item -ItemType Directory -Force -Path (Join-Path $StageDir $dir) | Out-Null
}
# Private research assets are local-only and may only be distributed privately; never package them.
Assert-NoPrivateResearch -Root $StageDir -Label 'release staging'

$runtimeInfo = Get-Item -LiteralPath (Join-Path $DistDir 'bin\SpindleRuntime.dll')
$builtAt = $runtimeInfo.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss')
$packagedAt = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss')
$versionText = @(
    'Spindle portable release package'
    'Package version: 0.1.0'
    'Target game: Genshin Impact PC 7.3.0 (zh-CN, YuanShen.exe, Windows x64)'
    'Runtime: SpindleRuntime 0.1.0'
    'Adapter: SpindleAdapter.Genshin 0.1.0'
    'Mapping: schemaVersion 2, 131 signature-scanned targets, 92 prologues verified (newest-version fallback enabled)'
    'Full symbol index: spindle.map (85,717,464 bytes, 1,316,303 records)'
    'Symbol index SHA256: ' + $mapHash.ToLowerInvariant()
    'Bundled mods: spindle.sample.fps_unlock 0.1.0, spindle.sample.freecam 0.1.0, spindle.sample.team_switch_skip 0.1.0, spindle.unlock 0.1.0'
    'Loader UI: 2026-12-27 dark overlay redesign (PAUSE toggle, CTRL+HOME fallback, default scale 85, hide_uid off)'
    'Toast stack: bottom-right, max 4 expanded cards, 220ms slide/reflow in, 180ms slide-out per-card expiry, duplicate count badge'
    'Launcher UI: native Win32/GDI+ borderless injector window (SpindleLauncher.exe; no WebView, no console window)'
    'Default FPS target: 120 (UI range 30-360; mod accepts 30-1000)'
    'Default FOV: 45 deg vertical (UI range 20-120; fov_limit_check=1 skips aim/special views <= 30 deg)'
    'Unlock module: 46 settings in one scrollable Loader page (38 hooks via Spindle API: 34 hook_attach, 3 hook_attach_instruction, 1 hook_attach_api; no local MinHook/asm/code patches)'
    'Unlock API audit: no AssetRegion.asm, no 5/9-byte code patches, no local signature scanning; RegionCompare/CheckCanOpenMap/CookEntity use Spindle instruction hooks'
    'Default burst animation: enabled (disable_burst_anim=0; UI toggle skips EventCamera close-up events)'
    'Default config seeding: loader_ui.txt and 3 mod configs embedded as RCDATA 200; missing config files/dirs are created on startup, existing files preserved'
    'Freecam trigger: END, default mode TOGGLE'
    'Team reading bar skip: enabled by default (DBAMOOKHKNE.MoveNext)'
    'Built: ' + $builtAt
    'Packaged: ' + $packagedAt
) -join [Environment]::NewLine
Write-Utf8Text -Path (Join-Path $StageDir 'VERSION.txt') -Text ($versionText + [Environment]::NewLine)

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
        throw ('private research or AI guidance material must never enter release zip: ' + $list)
    }
} finally {
    $zipInspect.Dispose()
}
$zipHash = Get-FileSha256 $ZipPath
Write-Utf8Text -Path $ZipShaPath -Text ($zipHash.ToLowerInvariant() + '  ' + [IO.Path]::GetFileName($ZipPath) + [Environment]::NewLine)

$verifiedExtractCount = 0
if (-not $SkipZipVerify) {
    $extractRoot = Join-Path ([IO.Path]::GetTempPath()) ('spindle-pkg-verify-' + [guid]::NewGuid().ToString('N'))
    try {
        [IO.Compression.ZipFile]::ExtractToDirectory($ZipPath, $extractRoot)
        $extractedPackage = Join-Path $extractRoot $PackageName
        $extractedSums = Join-Path $extractedPackage 'SHA256SUMS.txt'
        if (-not (Test-Path -LiteralPath $extractedSums -PathType Leaf)) {
            throw 'extracted package is missing SHA256SUMS.txt'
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
        if ($GameDir) {
            $checkOut = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $extractedPackage 'Start-Spindle.ps1') -CheckOnly -GameDir $GameDir 2>&1
            $checkCode = $LASTEXITCODE
            foreach ($line in @($checkOut)) { Write-Host ([string]$line) }
            if ($checkCode -ne 0) { throw ('Start-Spindle.ps1 -CheckOnly failed with exit code ' + $checkCode) }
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
