[CmdletBinding()]
param(
    [string]$GameDir = '',
    [int]$Fps = 0,
    [switch]$CheckOnly,
    [switch]$ReportOnly
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem -ErrorAction SilentlyContinue

$PackageRoot = $PSScriptRoot
$PackageVersion = '0.1.0'
$MappingVersion = '7.3.0'
$BinDir = Join-Path $PackageRoot 'bin'
$AdapterDir = Join-Path $PackageRoot 'adapters\genshin'
$MappingDir = Join-Path $PackageRoot 'mappings'
$ModsDir = Join-Path $PackageRoot 'mods'
$ConfigDir = Join-Path $PackageRoot 'config'
$LogDir = Join-Path $PackageRoot 'logs'
$OutDir = Join-Path $PackageRoot 'out'
$ReportDir = Join-Path $PackageRoot 'reports'
$RequestPath = Join-Path $OutDir 'launch.request.json'
$ResultPath = Join-Path $OutDir 'launch.result.json'
$ExitCodePath = Join-Path $OutDir 'injector.exit.txt'
$LogPath = Join-Path $LogDir 'spindle-loader.log'
$FpsConfigPath = Join-Path $ConfigDir 'mods\spindle.sample.fps_unlock\fps_unlock.txt'
$InjectorPath = Join-Path $BinDir 'SpindleInjector.exe'
$script:DetectedGameExe = ''

$RequiredFiles = @(
    'SpindleLauncher.exe',
    'bin\SpindleInjector.exe',
    'bin\SpindleRuntime.dll',
    'adapters\genshin\SpindleAdapter.Genshin.dll'
)

function Get-GameExeFromInput {
    param([string]$InputPath)
    if ([string]::IsNullOrWhiteSpace($InputPath)) { return $null }
    $p = $InputPath.Trim()
    if ($p.Length -ge 2 -and $p.StartsWith('"') -and $p.EndsWith('"')) {
        $p = $p.Substring(1, $p.Length - 2)
    }
    $p = [Environment]::ExpandEnvironmentVariables($p)
    try {
        if (Test-Path -LiteralPath $p -PathType Leaf) {
            $leaf = [IO.Path]::GetFileName($p)
            if ($leaf -ieq 'YuanShen.exe' -or $leaf -ieq 'GenshinImpact.exe') {
                return (Resolve-Path -LiteralPath $p).Path
            }
            return $null
        }
        if (Test-Path -LiteralPath $p -PathType Container) {
            foreach ($name in @('YuanShen.exe', 'GenshinImpact.exe')) {
                $candidate = Join-Path $p $name
                if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                    return (Resolve-Path -LiteralPath $candidate).Path
                }
            }
        }
    } catch {
        return $null
    }
    return $null
}

function Find-GameExe {
    param([string]$ExplicitPath)

    if (-not [string]::IsNullOrWhiteSpace($ExplicitPath)) {
        return Get-GameExeFromInput $ExplicitPath
    }
    if (-not [string]::IsNullOrWhiteSpace($env:SPINDLE_GAME_DIR)) {
        $found = Get-GameExeFromInput $env:SPINDLE_GAME_DIR
        if ($found) { return $found }
    }

    $relativeCandidates = @(
        'Program Files\miHoYo Launcher\games\Genshin Impact Game',
        'Program Files (x86)\miHoYo Launcher\games\Genshin Impact Game',
        'Program Files\HoYoPlay\games\Genshin Impact Game',
        'Program Files (x86)\HoYoPlay\games\Genshin Impact Game',
        'Program Files\Genshin Impact Game',
        'Program Files (x86)\Genshin Impact Game',
        'miHoYo Launcher\games\Genshin Impact Game',
        'HoYoPlay\games\Genshin Impact Game',
        'Games\miHoYo Launcher\games\Genshin Impact Game',
        'Games\HoYoPlay\games\Genshin Impact Game',
        'Games\Genshin Impact Game',
        'Genshin Impact Game'
    )

    $drives = @()
    try {
        $drives = @([IO.DriveInfo]::GetDrives() | Where-Object {
            $_.DriveType -eq [IO.DriveType]::Fixed -and $_.IsReady
        } | ForEach-Object { $_.Name.TrimEnd('\') })
    } catch { $drives = @() }

    foreach ($drive in $drives) {
        foreach ($rel in $relativeCandidates) {
            $candidate = Join-Path $drive $rel
            $found = Get-GameExeFromInput $candidate
            if ($found) { return $found }
        }
    }

    $regRoots = @(
        'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall',
        'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'
    )
    foreach ($root in $regRoots) {
        if (-not (Test-Path -LiteralPath $root)) { continue }
        try {
            $keys = @(Get-ChildItem -LiteralPath $root -ErrorAction SilentlyContinue)
        } catch { continue }
        foreach ($key in $keys) {
            try {
                $props = Get-ItemProperty -LiteralPath $key.PSPath -ErrorAction SilentlyContinue
                if ($null -eq $props) { continue }
                $displayName = [string]$props.DisplayName
                if ($displayName -notmatch 'Genshin|YuanShen|miHoYo|HoYoverse|HoYoPlay') { continue }
                foreach ($propName in @('InstallLocation', 'DisplayIcon', 'UninstallString')) {
                    $raw = $props.$propName
                    if (-not ($raw -is [string]) -or [string]::IsNullOrWhiteSpace($raw)) { continue }
                    $s = $raw.Trim()
                    if ($s.StartsWith('"')) {
                        $end = $s.IndexOf('"', 1)
                        if ($end -gt 1) { $s = $s.Substring(1, $end - 1) }
                    } else {
                        $s = ($s -split ',')[0].Trim()
                    }
                    $found = Get-GameExeFromInput $s
                    if ($found) { return $found }
                    if (Test-Path -LiteralPath $s -PathType Leaf) {
                        $dir = Split-Path -Parent $s
                        for ($i = 0; $i -lt 4 -and $dir; $i++) {
                            $found = Get-GameExeFromInput $dir
                            if ($found) { return $found }
                            $dir = Split-Path -Parent $dir
                        }
                    }
                }
            } catch { }
        }
    }
    return $null
}

function Ask-GameExe {
    while ($true) {
        Write-Host ''
        Write-Host 'YuanShen.exe / GenshinImpact.exe was not found automatically.' -ForegroundColor Yellow
        Write-Host 'Drag YuanShen.exe or GenshinImpact.exe (or its game folder) into this window, then press Enter.'
        Write-Host 'Leave empty and press Enter to cancel.'
        $typed = Read-Host 'Path'
        if ([string]::IsNullOrWhiteSpace($typed)) { return $null }
        $found = Get-GameExeFromInput $typed
        if ($found) { return $found }
        Write-Host 'Not found at that path. Select YuanShen.exe or GenshinImpact.exe inside the Genshin Impact Game folder.' -ForegroundColor Yellow
    }
}

function Get-ConfiguredFps {
    if (Test-Path -LiteralPath $FpsConfigPath -PathType Leaf) {
        try {
            foreach ($line in [IO.File]::ReadAllLines($FpsConfigPath, [Text.Encoding]::UTF8)) {
                if ($line -match '^\s*target\s*=\s*(-?\d+)\s*$') {
                    return [int]$Matches[1]
                }
            }
        } catch { }
    }
    return 120
}

function Get-ConfiguredFov {
    if (Test-Path -LiteralPath $FpsConfigPath -PathType Leaf) {
        try {
            foreach ($line in [IO.File]::ReadAllLines($FpsConfigPath, [Text.Encoding]::UTF8)) {
                if ($line -match '^\s*fov\s*=\s*(-?\d+(?:\.\d+)?)\s*$') {
                    return [string]$Matches[1]
                }
            }
        } catch { }
    }
    return '45'
}

function Get-ConfiguredBurstAnim {
    if (Test-Path -LiteralPath $FpsConfigPath -PathType Leaf) {
        try {
            foreach ($line in [IO.File]::ReadAllLines($FpsConfigPath, [Text.Encoding]::UTF8)) {
                if ($line -match '^\s*disable_burst_anim\s*=\s*(.*?)\s*$') {
                    $value = $Matches[1].Trim().ToLowerInvariant()
                    if ($value -match '^(1|true|on|yes)$') { return 'disabled' }
                    if ($value -match '^(0|false|off|no)$') { return 'enabled' }
                }
            }
        } catch { }
    }
    return 'enabled'
}

function Set-ConfiguredFps {
    param([int]$Value)
    $dir = Split-Path -Parent $FpsConfigPath
    if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    $lines = New-Object System.Collections.Generic.List[string]
    $replaced = $false
    if (Test-Path -LiteralPath $FpsConfigPath -PathType Leaf) {
        foreach ($line in [IO.File]::ReadAllLines($FpsConfigPath, [Text.Encoding]::UTF8)) {
            if (-not $replaced -and $line -match '^\s*target\s*=') {
                $lines.Add('target=' + $Value)
                $replaced = $true
            } else {
                $lines.Add($line)
            }
        }
    }
    if (-not $replaced) { $lines.Add('target=' + $Value) }
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [IO.File]::WriteAllLines($FpsConfigPath, $lines.ToArray(), $utf8NoBom)
}

function Get-FileSha256 {
    param([string]$Path)
    try {
        return (Get-FileHash -LiteralPath $Path -Algorithm SHA256 -ErrorAction Stop).Hash
    } catch {
        return 'n/a'
    }
}

function Read-Utf8Text {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $null }
    try {
        return [IO.File]::ReadAllText($Path, [Text.Encoding]::UTF8)
    } catch {
        return $null
    }
}

function New-Report {
    param([object]$InjectorExitCode = $null)

    if ($null -eq $InjectorExitCode -and (Test-Path -LiteralPath $ExitCodePath -PathType Leaf)) {
        $codeText = (Read-Utf8Text $ExitCodePath)
        if ($codeText -and $codeText.Trim() -match '^-?\d+$') {
            $InjectorExitCode = [int]$codeText.Trim()
        }
    }

    $requestText = Read-Utf8Text $RequestPath
    $resultText = Read-Utf8Text $ResultPath
    $request = $null
    $result = $null
    if ($requestText) {
        try { $request = $requestText | ConvertFrom-Json } catch { }
    }
    if ($resultText) {
        try { $result = $resultText | ConvertFrom-Json } catch { }
    }

    $targetExe = ''
    if ($result -and $result.targetExe) { $targetExe = [string]$result.targetExe }
    if (-not $targetExe -and $request -and $request.targetExe) { $targetExe = [string]$request.targetExe }
    if (-not $targetExe -and $script:DetectedGameExe) { $targetExe = $script:DetectedGameExe }

    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    if (-not (Test-Path -LiteralPath $ReportDir)) { New-Item -ItemType Directory -Force -Path $ReportDir | Out-Null }
    $reportSubDir = Join-Path $ReportDir ("Spindle-Report-$stamp")
    New-Item -ItemType Directory -Force -Path $reportSubDir | Out-Null
    $reportTextPath = Join-Path $reportSubDir 'report.txt'
    $zipPath = Join-Path $ReportDir ("Spindle-Report-$stamp.zip")

    $logCopied = $false
    $resultCopied = $false
    if (Test-Path -LiteralPath $LogPath -PathType Leaf) {
        try {
            Copy-Item -LiteralPath $LogPath -Destination (Join-Path $reportSubDir 'spindle-loader.log') -Force -ErrorAction Stop
            $logCopied = $true
        } catch { }
    }
    if (Test-Path -LiteralPath $ResultPath -PathType Leaf) {
        try {
            Copy-Item -LiteralPath $ResultPath -Destination (Join-Path $reportSubDir 'launch.result.json') -Force -ErrorAction Stop
            $resultCopied = $true
        } catch { }
    }

    $lines = New-Object System.Collections.Generic.List[string]
    function Add-ReportLine {
        param([string]$Text = '')
        $script:ReportLines.Add($Text)
    }
    $script:ReportLines = $lines

    Add-ReportLine 'Spindle runtime report'
    Add-ReportLine '============================'
    Add-ReportLine ("Generated : " + (Get-Date -Format 'yyyy-MM-dd HH:mm:ss zzz'))
    Add-ReportLine ("Computer  : " + $env:COMPUTERNAME)
    Add-ReportLine ("Package   : Spindle Runtime " + $PackageVersion + " / Genshin adapter " + $PackageVersion + " / mapping " + $MappingVersion)
    Add-ReportLine ''

    try {
        $os = Get-CimInstance Win32_OperatingSystem -ErrorAction Stop
        Add-ReportLine ("OS        : " + $os.Caption + " " + $os.Version + " build " + $os.BuildNumber + " " + $os.OSArchitecture)
    } catch {
        Add-ReportLine ("OS        : " + [Environment]::OSVersion.VersionString)
    }
    try {
        $cpus = @(Get-CimInstance Win32_Processor -ErrorAction Stop | ForEach-Object { $_.Name.Trim() })
        Add-ReportLine ("CPU       : " + ($cpus -join '; '))
    } catch { Add-ReportLine 'CPU       : n/a' }
    try {
        $gpus = @(Get-CimInstance Win32_VideoController -ErrorAction Stop | ForEach-Object {
            ([string]$_.Name) + ' driver ' + ([string]$_.DriverVersion)
        })
        Add-ReportLine ("GPU       : " + ($gpus -join '; '))
    } catch { Add-ReportLine 'GPU       : n/a' }
    try {
        $memGb = [math]::Round(((Get-CimInstance Win32_ComputerSystem -ErrorAction Stop).TotalPhysicalMemory / 1GB), 1)
        Add-ReportLine ("RAM       : " + $memGb + ' GB')
    } catch { Add-ReportLine 'RAM       : n/a' }
    Add-ReportLine ("PowerShell: " + $PSVersionTable.PSVersion.ToString() + " (" + [Environment]::Version.ToString() + ")")
    Add-ReportLine ''

    Add-ReportLine ("Game path : " + $(if ($targetExe) { $targetExe } else { '(not found)' }))
    if ($targetExe -and (Test-Path -LiteralPath $targetExe -PathType Leaf)) {
        try {
            $gi = Get-Item -LiteralPath $targetExe
            Add-ReportLine ("Game size : " + $gi.Length + " bytes")
            Add-ReportLine ("Game time : " + $gi.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss'))
            Add-ReportLine ("Game Unity: " + $gi.VersionInfo.FileVersion + " / " + $gi.VersionInfo.ProductVersion)
        } catch { }
        Add-ReportLine ("Game SHA256: " + (Get-FileSha256 $targetExe))
    } else {
        Add-ReportLine 'Game SHA256: n/a'
    }
    Add-ReportLine ("Target FPS: " + (Get-ConfiguredFps))
    Add-ReportLine ("Target FOV: " + (Get-ConfiguredFov))
    Add-ReportLine ("Burst Animation: " + (Get-ConfiguredBurstAnim))
    if ($null -ne $InjectorExitCode) {
        Add-ReportLine ("Injector exit code: " + $InjectorExitCode)
    } else {
        Add-ReportLine 'Injector exit code: (not recorded)'
    }
    Add-ReportLine ''

    Add-ReportLine 'Result summary'
    Add-ReportLine '--------------'
    if ($result) {
        Add-ReportLine ("ok=" + $result.ok + " status=" + $result.status + " stage=" + $result.stage + " statusCode=" + $result.statusCode)
        Add-ReportLine ("message=" + $result.message)
        Add-ReportLine ("pid=" + $result.pid + " resumed=" + $result.resumed + " targetTerminated=" + $result.targetTerminated + " loadedMods=" + $result.loadedMods)
        if ($result.adapter) {
            Add-ReportLine ("adapter=" + $result.adapter.id + " version=" + $result.adapter.version + " gameVersion=" + $result.adapter.gameVersion)
        }
        if ($result.mods) {
            foreach ($m in @($result.mods)) {
                Add-ReportLine ("mod: id=" + $m.id + " version=" + $m.version + " order=" + $m.order + " dll=" + $m.dll + " hasClient=" + $m.hasClient)
            }
        }
    } else {
        Add-ReportLine 'No launch.result.json was produced.'
    }
    Add-ReportLine ''

    Add-ReportLine 'Raw launch.result.json'
    Add-ReportLine '----------------------'
    if ($resultText) { Add-ReportLine $resultText.TrimEnd() } else { Add-ReportLine '(missing)' }
    Add-ReportLine ''
    Add-ReportLine 'Raw launch.request.json'
    Add-ReportLine '-----------------------'
    if ($requestText) { Add-ReportLine $requestText.TrimEnd() } else { Add-ReportLine '(missing)' }
    Add-ReportLine ''

    Add-ReportLine 'Log highlights'
    Add-ReportLine '--------------'
    if ($logCopied) {
        Add-ReportLine 'Full log: spindle-loader.log (in this report folder)'
    } else {
        Add-ReportLine 'Full log could not be copied (not created or still locked).'
    }
    $logText = Read-Utf8Text $LogPath
    if ($logText) {
        $allLogLines = @($logText -split "\r?\n")
        $keyLines = @($allLogLines | Where-Object {
            $_ -match 'mapping|signature|adapter|mod|hook|error|fail|runtime initialized|SpindleRuntime|fps_unlock: config|freecam: config|unlock:|uid_hide|overlay:|target='
        })
        if ($keyLines.Count -gt 0) {
            $head = @($keyLines | Select-Object -First 60)
            foreach ($l in $head) { Add-ReportLine $l }
            if ($keyLines.Count -gt 100) {
                Add-ReportLine ('... (' + ($keyLines.Count - 100) + ' key lines omitted) ...')
                $tailKey = @($keyLines | Select-Object -Last 40)
                foreach ($l in $tailKey) { Add-ReportLine $l }
            } elseif ($keyLines.Count -gt 60) {
                $rest = @($keyLines | Select-Object -Skip 60)
                foreach ($l in $rest) { Add-ReportLine $l }
            }
        } else {
            Add-ReportLine '(no key lines matched)'
        }
        Add-ReportLine ''
        Add-ReportLine 'Log tail (last 50 lines)'
        Add-ReportLine '------------------------'
        foreach ($l in @($allLogLines | Select-Object -Last 50)) { Add-ReportLine $l }
    } else {
        Add-ReportLine '(no log available)'
    }

    $utf8Bom = New-Object System.Text.UTF8Encoding($true)
    [IO.File]::WriteAllLines($reportTextPath, $lines.ToArray(), $utf8Bom)

    $zipOk = $false
    try {
        if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
        [System.IO.Compression.ZipFile]::CreateFromDirectory($reportSubDir, $zipPath, [System.IO.Compression.CompressionLevel]::Optimal, $true)
        $zipOk = $true
    } catch {
        Write-Host ("Report zip creation failed: " + $_.Exception.Message) -ForegroundColor Yellow
    }
    if ($zipOk) { return $zipPath }
    return $reportTextPath
}

if ($ReportOnly) {
    if (-not (Test-Path -LiteralPath $LogPath) -and -not (Test-Path -LiteralPath $ResultPath) -and -not (Test-Path -LiteralPath $ExitCodePath)) {
        Write-Host 'No report data found yet. Run Start-Spindle.cmd first.' -ForegroundColor Red
        exit 4
    }
    $report = New-Report
    Write-Host ("Report: " + $report) -ForegroundColor Cyan
    exit 0
}

$missing = @()
foreach ($rel in $RequiredFiles) {
    if (-not (Test-Path -LiteralPath (Join-Path $PackageRoot $rel) -PathType Leaf)) {
        $missing += $rel
    }
}
if ($missing.Count -gt 0) {
    Write-Host 'Package is incomplete. Keep the whole extracted folder together.' -ForegroundColor Red
    foreach ($m in $missing) { Write-Host ("  missing: " + $m) }
    exit 2
}

if ($Fps -ne 0) {
    if ($Fps -lt 30 -or $Fps -gt 1000) {
        Write-Host 'Fps must be between 30 and 1000.' -ForegroundColor Red
        exit 1
    }
    Set-ConfiguredFps $Fps
}

$gameExe = Find-GameExe $GameDir
if (-not $gameExe -and -not $CheckOnly) {
    $gameExe = Ask-GameExe
}
if (-not $gameExe) {
    if ($CheckOnly) {
        Write-Host 'CHECK FAILED: YuanShen.exe / GenshinImpact.exe was not found automatically.' -ForegroundColor Yellow
        Write-Host 'Pass the game path explicitly, for example:'
        Write-Host '  Start-Spindle.cmd "D:\Games\Genshin Impact Game"'
    } else {
        Write-Host 'Cancelled: no game executable was selected.' -ForegroundColor Yellow
    }
    exit 2
}
$script:DetectedGameExe = $gameExe

$gameModule = [IO.Path]::GetFileName($gameExe)
$mappingNamespace = if ($gameModule -ieq 'GenshinImpact.exe') { 'genshin-os' } else { 'genshin' }
$mappingRoot = Join-Path $MappingDir $mappingNamespace
$MappingVersionName = $null
if (Test-Path -LiteralPath $mappingRoot -PathType Container) {
    $MappingVersionName = Get-ChildItem -LiteralPath $mappingRoot -Directory -ErrorAction SilentlyContinue |
        Where-Object {
            $_.Name -match '^\d+(\.\d+){0,3}$' -and
            (Test-Path -LiteralPath (Join-Path $_.FullName 'core.json') -PathType Leaf)
        } |
        Sort-Object { [version]$_.Name } -Descending |
        Select-Object -First 1 -ExpandProperty Name
}
if (-not $MappingVersionName) {
    Write-Host ("Missing mapping: mappings\" + $mappingNamespace + "\<version>\core.json") -ForegroundColor Red
    exit 2
}
$MappingVersion = $MappingVersionName
$MappingRel = 'mappings\' + $mappingNamespace + '\' + $MappingVersionName
$mappingFiles = @(
    ($MappingRel + '\core.json'),
    ($MappingRel + '\spindle.map'),
    ($MappingRel + '\spindle.map.sha256')
)
foreach ($rel in $mappingFiles) {
    if (-not (Test-Path -LiteralPath (Join-Path $PackageRoot $rel) -PathType Leaf)) {
        Write-Host ("Missing mapping file: " + $rel) -ForegroundColor Red
        exit 2
    }
}
$RequiredFiles += $mappingFiles

Write-Host ("Spindle package: " + $PackageRoot)
Write-Host ("Game exe       : " + $gameExe)

if ($CheckOnly) {
    $gi = Get-Item -LiteralPath $gameExe
    Write-Host ("Game size      : " + $gi.Length + " bytes")
    Write-Host ("Game modified  : " + $gi.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss'))
    Write-Host ("Game SHA256    : " + (Get-FileSha256 $gameExe))
    Write-Host ("Configured FPS : " + (Get-ConfiguredFps))
    Write-Host ("Configured FOV : " + (Get-ConfiguredFov))
    Write-Host ("Burst Anim     : " + (Get-ConfiguredBurstAnim))
    Write-Host ("Package files  : OK (" + $RequiredFiles.Count + " required files)")
    Write-Host 'CHECK OK: package looks usable; game was not started.' -ForegroundColor Green
    exit 0
}

$running = @(Get-Process -Name 'YuanShen', 'GenshinImpact' -ErrorAction SilentlyContinue)
if ($running.Count -gt 0) {
    $pids = ($running | ForEach-Object { $_.Id }) -join ', '
    Write-Host ("Game is already running (PID: " + $pids + "). Close it first, then run Start-Spindle again.") -ForegroundColor Red
    exit 3
}

foreach ($d in @($LogDir, $OutDir)) {
    if (-not (Test-Path -LiteralPath $d)) { New-Item -ItemType Directory -Force -Path $d | Out-Null }
}

if (Test-Path -LiteralPath $LogPath -PathType Leaf) {
    try {
        $archiveDir = Join-Path $LogDir 'archive'
        if (-not (Test-Path -LiteralPath $archiveDir)) { New-Item -ItemType Directory -Force -Path $archiveDir | Out-Null }
        $archiveName = 'spindle-loader.' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff') + '.log'
        Move-Item -LiteralPath $LogPath -Destination (Join-Path $archiveDir $archiveName) -Force
    } catch { }
}
if (Test-Path -LiteralPath $ResultPath) { Remove-Item -LiteralPath $ResultPath -Force -ErrorAction SilentlyContinue }
if (Test-Path -LiteralPath $ExitCodePath) { Remove-Item -LiteralPath $ExitCodePath -Force -ErrorAction SilentlyContinue }

$gameFolder = Split-Path -Parent $gameExe
$request = [ordered]@{
    schemaVersion = 1
    targetExe = $gameExe
    arguments = @()
    workingDirectory = $gameFolder
    runtimeDir = $BinDir
    adapterDir = $AdapterDir
    adapterModule = 'SpindleAdapter.Genshin.dll'
    modsDir = $ModsDir
    configDir = $ConfigDir
    logDir = $LogDir
    mappingDir = $MappingDir
    resultPath = $ResultPath
    gameId = 'genshin'
    gameVersion = $MappingVersion
    timeoutMs = 30000
}
$requestJson = $request | ConvertTo-Json -Depth 8
[IO.File]::WriteAllText($RequestPath, $requestJson + [Environment]::NewLine, (New-Object System.Text.UTF8Encoding($false)))

Write-Host ("Target FPS     : " + (Get-ConfiguredFps))
Write-Host ("Target FOV     : " + (Get-ConfiguredFov))
Write-Host ("Burst Anim     : " + (Get-ConfiguredBurstAnim))
if ($Fps -eq 0) {
    Write-Host 'Tip: Start-Spindle.cmd -Fps 165 sets the FPS limit for this and later runs.'
}
Write-Host 'Starting injector... approve the Windows UAC prompt if it appears.'
& $InjectorPath --request $RequestPath
$injectorCode = $LASTEXITCODE
[IO.File]::WriteAllText($ExitCodePath, ([string]$injectorCode + [Environment]::NewLine), [Text.Encoding]::ASCII)

$result = $null
$resultText = Read-Utf8Text $ResultPath
if ($resultText) {
    try { $result = $resultText | ConvertFrom-Json } catch { }
}

$report = New-Report -InjectorExitCode $injectorCode

Write-Host ''
if ($result -and $result.ok) {
    $modIds = @()
    if ($result.mods) { $modIds = @($result.mods | ForEach-Object { $_.id }) }
    Write-Host ("SUCCESS: injected, status=" + $result.status + " pid=" + $result.pid + " adapter=" + $result.adapter.id + " mods=" + $result.loadedMods) -ForegroundColor Green
    Write-Host ("Loaded mods: " + ($modIds -join ', '))
    Write-Host 'Genshin is starting. Play for a while, then run Make-Report.cmd and send the report zip back.'
    Write-Host ("Report zip: " + $report) -ForegroundColor Cyan
    exit 0
} else {
    $msg = 'no launch.result.json'
    $status = 'failed'
    $stage = ''
    $statusCode = ''
    if ($result) {
        $msg = [string]$result.message
        $status = [string]$result.status
        $stage = [string]$result.stage
        $statusCode = [string]$result.statusCode
    }
    Write-Host ("FAILED: status=" + $status + " stage=" + $stage + " statusCode=" + $statusCode + " injectorExit=" + $injectorCode) -ForegroundColor Red
    Write-Host ("Message: " + $msg)
    Write-Host ("Report zip: " + $report) -ForegroundColor Cyan
    Write-Host 'Send the report zip back to the developer for adaptation.'
    exit 1
}
