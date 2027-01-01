[CmdletBinding()]
param(
    [string]$PackageName = 'Spindle-Offline-Full-Genshin-7.3.0',
    [string]$GameDir = '',
    [string]$OptionalModsRoot = '',
    [switch]$SkipZipVerify
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

$RepoRoot = Split-Path -Parent $PSScriptRoot
$TemplateDir = Join-Path $PSScriptRoot 'release-template'
$DistDir = Join-Path $RepoRoot 'dist'
$DocsDir = Join-Path $RepoRoot 'docs'
$LauncherExeSrc = Join-Path $RepoRoot 'src\Spindle.Launcher\src-tauri\target\release\spindle-launcher.exe'
$ShareRoot = Join-Path $RepoRoot 'build\share'
$StageDir = Join-Path $ShareRoot $PackageName
$ZipPath = Join-Path $ShareRoot ($PackageName + '.zip')
$ZipShaPath = $ZipPath + '.sha256'
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

if ([string]::IsNullOrWhiteSpace($OptionalModsRoot)) {
    $OptionalModsRoot = Join-Path (Split-Path -Parent $RepoRoot) 'Spindle-Mods\mods'
}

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

function Assert-NoBuildOrPersonalArtifacts {
    param([string]$Root)
    $bad = @(Get-ChildItem -LiteralPath $Root -Recurse -File -Force | Where-Object {
        $_.Extension -match '^\.(pdb|ilk|obj|lib|exp|log)$'
    })
    if ($bad.Count -gt 0) {
        $list = ($bad | ForEach-Object { $_.FullName.Substring($Root.Length + 1) }) -join ', '
        throw ('unexpected build/log artifact in offline staging: ' + $list)
    }
}

if (-not (Test-Path -LiteralPath $LauncherExeSrc -PathType Leaf)) {
    throw ('missing Release Spindle Launcher executable: ' + $LauncherExeSrc + '; run pnpm tauri build --no-bundle first.')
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
    'mods\unlock\spindle.ui.json',
    'mods\fsr_bridge\fsr_bridge.dll',
    'mods\fsr_bridge\spindle.mod.json',
    'mods\fsr_bridge\spindle.ui.json',
    'mods\fsr_bridge\release.json',
    'mods\fsr_bridge\AMD\amd_fidelityfx_upscaler_dx12.dll',
    'mods\fsr_bridge\AMD\FidelityFX_v2_LICENSE.md',
    'mods\fsr_bridge\Bridge\Dx11FsrBridge.dll',
    'mods\fsr_bridge\Bridge\Dx11FsrBridge.ini',
    'mods\fsr_bridge\Bridge\NVIDIA-NGX-SDK-LICENSE.txt'
)
foreach ($rel in $requiredDist) {
    $p = Join-Path $DistDir $rel
    if (-not (Test-Path -LiteralPath $p -PathType Leaf)) {
        throw ('dist is missing ' + $rel + '; build Runtime and install fsr_bridge into dist first.')
    }
}

$templateScripts = @(
    'Start-Spindle.ps1',
    'Start-Spindle.cmd',
    'Check-Spindle.cmd',
    'Make-Report.cmd',
    'THIRD-PARTY-LICENSES.txt'
)
foreach ($name in $templateScripts) {
    $p = Join-Path $TemplateDir $name
    if (-not (Test-Path -LiteralPath $p -PathType Leaf)) {
        throw ('release template is missing ' + $name)
    }
}

$publicDocs = @(
    'ARCHITECTURE.md',
    'MAINTAINERS.md',
    'MODDING.md',
    'RUNBOOK.md',
    'SPINDLE_MAP.md',
    'UNLOCK_PORT.md'
)
foreach ($doc in $publicDocs) {
    $p = Join-Path $DocsDir $doc
    if (-not (Test-Path -LiteralPath $p -PathType Leaf)) {
        throw ('public doc is missing: docs\' + $doc)
    }
}

# Verify spindle.map SHA-256 against sidecar.
$mapPath = Join-Path $DistDir 'mappings\genshin\7.3.0\spindle.map'
$sidecarPath = Join-Path $DistDir 'mappings\genshin\7.3.0\spindle.map.sha256'
$mapHash = Get-FileSha256 $mapPath
$sidecarHash = ((Get-Content -LiteralPath $sidecarPath -Raw).Trim() -split '\s+')[0]
if ($mapHash -ine $sidecarHash) {
    throw ('spindle.map SHA256 does not match sidecar: actual=' + $mapHash + ' sidecar=' + $sidecarHash)
}

# Verify fsr_bridge payload SHA-256 against release.json.
$fsrReleasePath = Join-Path $DistDir 'mods\fsr_bridge\release.json'
$fsrRelease = Get-Content -LiteralPath $fsrReleasePath -Raw | ConvertFrom-Json
$bridgeDllHash = Get-FileSha256 (Join-Path $DistDir 'mods\fsr_bridge\Bridge\Dx11FsrBridge.dll')
$ffxDllHash = Get-FileSha256 (Join-Path $DistDir 'mods\fsr_bridge\AMD\amd_fidelityfx_upscaler_dx12.dll')
if ($bridgeDllHash -ine $fsrRelease.bridgeDllSha256) {
    throw ('Dx11FsrBridge.dll SHA256 mismatch: actual=' + $bridgeDllHash + ' expected=' + $fsrRelease.bridgeDllSha256)
}
if ($ffxDllHash -ine $fsrRelease.ffxDllSha256) {
    throw ('amd_fidelityfx_upscaler_dx12.dll SHA256 mismatch: actual=' + $ffxDllHash + ' expected=' + $fsrRelease.ffxDllSha256)
}

if (-not (Test-Path -LiteralPath $ShareRoot)) {
    New-Item -ItemType Directory -Force -Path $ShareRoot | Out-Null
}
if (Test-Path -LiteralPath $StageDir) {
    Remove-Item -LiteralPath $StageDir -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

# 1. Desktop Launcher (Tauri + Bridge.Mys + Agent) and fallback Win32 injector launcher.
Copy-Item -LiteralPath $LauncherExeSrc -Destination (Join-Path $StageDir 'Spindle.exe') -Force
Copy-Item -LiteralPath (Join-Path $DistDir 'SpindleLauncher.exe') -Destination (Join-Path $StageDir 'SpindleLauncher.exe') -Force

# 2. Runtime core, adapter, and mappings.
foreach ($dir in @('bin', 'adapters', 'mappings')) {
    Copy-Item -LiteralPath (Join-Path $DistDir $dir) -Destination (Join-Path $StageDir $dir) -Recurse -Force
}

# 3. All active mods (4 bundled first-party mods + fsr_bridge full payload).
$modsStage = Join-Path $StageDir 'mods'
New-Item -ItemType Directory -Force -Path $modsStage | Out-Null
foreach ($mod in @('fps_unlock', 'team_switch_skip', 'freecam', 'unlock', 'fsr_bridge')) {
    Copy-Item -LiteralPath (Join-Path $DistDir ('mods\' + $mod)) -Destination (Join-Path $modsStage $mod) -Recurse -Force
}

# 4. Optional diagnostic sample mod (hello_mod), kept separate so it does not spam normal gameplay logs.
$includedHelloMod = $false
$helloSrcDir = Join-Path $OptionalModsRoot 'hello_mod'
if ((Test-Path -LiteralPath (Join-Path $helloSrcDir 'hello_mod.dll') -PathType Leaf) -and
    (Test-Path -LiteralPath (Join-Path $helloSrcDir 'spindle.mod.json') -PathType Leaf)) {
    $helloStage = Join-Path $StageDir 'optional-mods\hello_mod'
    New-Item -ItemType Directory -Force -Path $helloStage | Out-Null
    Copy-Item -LiteralPath (Join-Path $helloSrcDir 'hello_mod.dll') -Destination (Join-Path $helloStage 'hello_mod.dll') -Force
    Copy-Item -LiteralPath (Join-Path $helloSrcDir 'spindle.mod.json') -Destination (Join-Path $helloStage 'spindle.mod.json') -Force
    $helloReadme = Join-Path $RepoRoot 'tools\samples\hello_mod\README.md'
    if (Test-Path -LiteralPath $helloReadme -PathType Leaf) {
        Copy-Item -LiteralPath $helloReadme -Destination (Join-Path $helloStage 'README.md') -Force
    }
    $includedHelloMod = $true
}

# 5. Clean default config templates, CLI helpers, empty runtime dirs, public docs, and licenses.
Copy-Item -LiteralPath (Join-Path $TemplateDir 'config') -Destination (Join-Path $StageDir 'config') -Recurse -Force
foreach ($name in $templateScripts) {
    Copy-Item -LiteralPath (Join-Path $TemplateDir $name) -Destination (Join-Path $StageDir $name) -Force
}
foreach ($dir in @('logs', 'out', 'reports')) {
    New-Item -ItemType Directory -Force -Path (Join-Path $StageDir $dir) | Out-Null
}

$docsStage = Join-Path $StageDir 'docs'
New-Item -ItemType Directory -Force -Path $docsStage | Out-Null
foreach ($doc in $publicDocs) {
    Copy-Item -LiteralPath (Join-Path $DocsDir $doc) -Destination (Join-Path $docsStage $doc) -Force
}

Copy-Item -LiteralPath (Join-Path $RepoRoot 'LICENSE') -Destination (Join-Path $StageDir 'LICENSE-MIT.txt') -Force
Copy-Item -LiteralPath (Join-Path $RepoRoot 'src\Spindle.Runtime\LICENSE') -Destination (Join-Path $StageDir 'LICENSE-RUNTIME-AGPLv3.txt') -Force

# Guard against private research leaks or stray build/log artifacts.
Assert-NoPrivateResearch -Root $StageDir -Label 'offline bundle staging'
Assert-NoBuildOrPersonalArtifacts -Root $StageDir

$launcherInfo = Get-Item -LiteralPath (Join-Path $StageDir 'Spindle.exe')
$runtimeInfo = Get-Item -LiteralPath (Join-Path $StageDir 'bin\SpindleRuntime.dll')
$launcherHash = (Get-FileSha256 (Join-Path $StageDir 'Spindle.exe')).ToLowerInvariant()
$runtimeHash = (Get-FileSha256 (Join-Path $StageDir 'bin\SpindleRuntime.dll')).ToLowerInvariant()
$packagedAt = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss')

$readmeLines = @(
    '=========================================================================='
    '  Spindle 完整离线分发包（Genshin Impact PC 7.3.0 / Windows x64）'
    '=========================================================================='
    ''
    '本压缩包已包含全部可执行模块、映射与全量符号表、全部模组与公开文档，'
    '解压到任意本地目录后即可直接使用（无需下载运行时组件）。'
    ''
    '1. 快速开始'
    '--------------------------------------------------------------------------'
    '  1) 将本压缩包完整解压到不含特殊权限限制的目录（例如 D:\Spindle-Portable）。'
    '  2) 双击根目录的 Spindle.exe 启动新版桌面启动器。'
    '     - 首次启动会自动检测同目录下的 Runtime/映射/模组，并自动查找 YuanShen.exe。'
    '     - 如未自动找到游戏，可在设置页点击「全盘查找」或手动指定 YuanShen.exe。'
    '     - 点击「启动游戏」即可按需注入运行期并加载模组（需要管理员权限 UAC 确认）。'
    '  3) 备用启动方式（无需 WebView2）：'
    '     - 双击 SpindleLauncher.exe（原生 Win32 轻量注入界面）；'
    '     - 或双击 Start-Spindle.cmd / Check-Spindle.cmd 进行命令行自检与启动。'
    ''
    '2. 已包含模块清单'
    '--------------------------------------------------------------------------'
    '  - Spindle.exe'
    '      桌面启动器（MIT），内置：'
    '      * 启动器主页 / 模组配置编辑 / 映射与 SHA-256 校验 / 实时日志诊断'
    '      * 高速分块游戏下载器 & NTFS MFT 全盘游戏扫描'
    '      * Spindle.Bridge.Mys：米游社多账号管理、实时便笺/签到、游戏二维码自动登录、'
    '        祈愿记录查询与 UIGF v3.0 / v4.0 导入导出'
    '      * Spindle.Agent：多模型智能助手（OpenAI 兼容 / Anthropic / Gemini / Ollama）、'
    '        思考强度调节、风险审批与自动化任务，内置 docs\ 本地离线文档检索'
    '  - SpindleLauncher.exe / bin\SpindleInjector.exe / bin\SpindleRuntime.dll'
    '      Spindle 注入运行期与原生 Win32 备用启动器（GNU AGPL v3.0）'
    '  - adapters\genshin\SpindleAdapter.Genshin.dll'
    '      原神 7.3.0 适配器'
    '  - mappings\genshin\7.3.0\'
    '      core.json（131 特征目标 / 92 prologue 校验）'
    '      spindle.map（85.7 MB 全量符号索引，1,316,303 条记录）+ spindle.map.sha256'
    ''
    '3. 已包含模组清单'
    '--------------------------------------------------------------------------'
    '  默认启用目录 mods\：'
    '  - fps_unlock       : 帧率解锁与视角 FOV 控制（默认 120 FPS / 45 deg）'
    '  - freecam          : 自由视角相机（快捷键 END，默认开关模式）'
    '  - team_switch_skip : 跳过切换队伍读条'
    '  - unlock           : 综合解锁功能页（46 项可调设置，经 Spindle API 挂载）'
    '  - fsr_bridge       : Genshin FSR Bridge ' + $fsrRelease.releaseTag + ' 完整离线宿主'
    '                       （含 AMD FidelityFX DX12 DLL 与 Dx11FsrBridge.dll，'
    '                        默认 RenderScaleOwner=spindle 避免与 unlock 冲突；'
    '                        可在游戏内 Loader UI「FSR Bridge」页调整，重启游戏生效）'
)
if ($includedHelloMod) {
    $readmeLines += @(
        ''
        '  可选诊断模组 optional-mods\：'
        '  - hello_mod        : 生命周期与符号解析诊断样例（不安装 Hook；如需排查注入'
        '                       问题，将其整个目录复制到 mods\ 即可）'
    )
}
$readmeLines += @(
    ''
    '4. 游戏内快捷键与配置位置'
    '--------------------------------------------------------------------------'
    '  - PAUSE（备用 CTRL+HOME）：打开 / 隐藏游戏内 Spindle Loader UI'
    '  - END                   ：开关自由视角（freecam）'
    '  - Insert                ：FSR Bridge 内置 OSD 开关（需先开启 BridgeOsd）'
    '  - 模组配置目录          ：本包下的 config\（首次启动缺失项会自动生成，不覆盖已有配置）'
    '  - 启动器偏好/账号数据   ：%APPDATA%\SpindleLauncher（不随本包分发）'
    ''
    '5. 系统环境要求'
    '--------------------------------------------------------------------------'
    '  - Windows 10 / 11 64 位（x64）'
    '  - Microsoft Edge WebView2 Runtime（Windows 11 及新版 Windows 10 已预装；'
    '    如未安装可改用 SpindleLauncher.exe）'
    '  - 如启用 mods\fsr_bridge，目标机器需已安装 Visual C++ 2015-2022 x64 运行库'
    '    （绝大多数已安装 PC 游戏环境已自带；如不需要 FSR Bridge，可删除 mods\fsr_bridge'
    '    或在 config\mods\fsr_bridge\fsr_bridge.txt 中将 Enabled 改为 0）'
    '  - 在线功能（米游社、祈愿同步、云端大模型、官服背景拉取）需联网使用，'
    '    其余启动/注入/模组/本地文档检索均可完全离线运行。'
    ''
    '6. 完整性校验与许可证'
    '--------------------------------------------------------------------------'
    '  - 所有文件 SHA-256 清单见 SHA256SUMS.txt，详细版本清单见 VERSION.txt。'
    '  - 启动器 / Bridge.Mys / Agent 遵循 MIT 许可（LICENSE-MIT.txt）；'
    '  - Runtime / Adapter / Mappings / 第一方模组遵循 GNU AGPL v3.0（LICENSE-RUNTIME-AGPLv3.txt）；'
    '  - 第三方组件许可见 THIRD-PARTY-LICENSES.txt 及 mods\fsr_bridge\ 内对应许可文件。'
    ''
)
Write-Utf8Text -Path (Join-Path $StageDir 'README.txt') -Text (($readmeLines -join [Environment]::NewLine) + [Environment]::NewLine)

$activeModsList = 'fps_unlock, freecam, team_switch_skip, unlock, fsr_bridge (' + $fsrRelease.releaseTag + ')'
$optionalModsList = if ($includedHelloMod) { 'hello_mod (optional-mods\hello_mod)' } else { 'none' }

$versionLines = @(
    'Spindle Full Offline Distribution Bundle'
    'Package: ' + $PackageName
    'Version: 0.1.0'
    'Target game: Genshin Impact PC 7.3.0 (zh-CN, YuanShen.exe, Windows x64)'
    'Desktop Launcher: Spindle.exe (Tauri v2 + Spindle.Bridge.Mys + Spindle.Agent, MIT)'
    'Desktop Launcher Built: ' + $launcherInfo.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss')
    'Desktop Launcher Size: ' + $launcherInfo.Length + ' bytes'
    'Desktop Launcher SHA256: ' + $launcherHash
    'Fallback Launcher: SpindleLauncher.exe (Win32/GDI+, GNU AGPL v3.0)'
    'Runtime: SpindleRuntime 0.1.0 (GNU AGPL v3.0)'
    'Runtime Built: ' + $runtimeInfo.LastWriteTime.ToString('yyyy-MM-dd HH:mm:ss')
    'Runtime SHA256: ' + $runtimeHash
    'Adapter: SpindleAdapter.Genshin 0.1.0'
    'Mapping: genshin/7.3.0 (schemaVersion 2, 131 targets, 92 prologues)'
    'Symbol Index: spindle.map (85,717,464 bytes, 1,316,303 records)'
    'Symbol Index SHA256: ' + $mapHash.ToLowerInvariant()
    'Active Mods: ' + $activeModsList
    'Optional Mods: ' + $optionalModsList
    'FSR Bridge Release: ' + $fsrRelease.repository + ' ' + $fsrRelease.releaseTag
    'FSR Bridge Dx11FsrBridge.dll SHA256: ' + $bridgeDllHash.ToLowerInvariant()
    'FSR Bridge amd_fidelityfx_upscaler_dx12.dll SHA256: ' + $ffxDllHash.ToLowerInvariant()
    'Offline Docs Included: ' + ($publicDocs -join ', ')
    'Packaged: ' + $packagedAt
)
Write-Utf8Text -Path (Join-Path $StageDir 'VERSION.txt') -Text (($versionLines -join [Environment]::NewLine) + [Environment]::NewLine)

# Generate SHA256SUMS.txt covering every staged file.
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

# Create zip archive.
if (Test-Path -LiteralPath $ZipPath) { Remove-Item -LiteralPath $ZipPath -Force }
[IO.Compression.ZipFile]::CreateFromDirectory($StageDir, $ZipPath, [IO.Compression.CompressionLevel]::Optimal, $true)

# Inspect zip entries to guarantee zero private research leaks.
$zipInspect = [IO.Compression.ZipFile]::OpenRead($ZipPath)
try {
    $zipLeaks = @($zipInspect.Entries | Where-Object { ($_.FullName -match '(^|[\\/])research([\\/]|$)') -or ($_.FullName -match '(^|[\\/])(AGENTS|CLAUDE|GEMINI)\.md$|(^|[\\/])\.(cursorrules|windsurfrules|clinerules)$|(^|[\\/])copilot-instructions\.md$') })
    if ($zipLeaks.Count -gt 0) {
        $list = ($zipLeaks | ForEach-Object { $_.FullName }) -join ', '
        Remove-Item -LiteralPath $ZipPath -Force -ErrorAction SilentlyContinue
        throw ('private research or AI guidance material must never enter offline zip: ' + $list)
    }
} finally {
    $zipInspect.Dispose()
}

$zipHash = Get-FileSha256 $ZipPath
Write-Utf8Text -Path $ZipShaPath -Text ($zipHash.ToLowerInvariant() + '  ' + [IO.Path]::GetFileName($ZipPath) + [Environment]::NewLine)

# Extract zip to temp directory and verify every single file hash.
$verifiedExtractCount = 0
if (-not $SkipZipVerify) {
    $extractRoot = Join-Path ([IO.Path]::GetTempPath()) ('spindle-offline-verify-' + [guid]::NewGuid().ToString('N'))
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
Write-Host ('OFFLINE PACKAGE : ' + $ZipPath)
Write-Host ('STAGED DIR      : ' + $StageDir)
Write-Host ('SIZE            : ' + $zipInfo.Length + ' bytes (' + [math]::Round($zipInfo.Length / 1MB, 2) + ' MiB)')
Write-Host ('SHA256          : ' + $zipHash.ToLowerInvariant())
Write-Host ('STAGED FILES    : ' + $sumLines.Count + ' (+ SHA256SUMS.txt)')
Write-Host ('ACTIVE MODS     : ' + $activeModsList)
Write-Host ('OPTIONAL MODS   : ' + $optionalModsList)
if (-not $SkipZipVerify) {
    Write-Host ('ZIP VERIFY      : extracted SHA256SUMS ' + $verifiedExtractCount + '/' + $sumLines.Count + ' passed')
}
