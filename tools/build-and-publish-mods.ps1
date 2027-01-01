<#
.SYNOPSIS
Builds Spindle mods, syncs binary packages into D:\Spindle-Mods, regenerates
manifests/index.json, and automatically commits and pushes to origin.
#>
[CmdletBinding()]
param(
    [string]$Configuration = 'Release',
    [string]$ModsRepoDir = 'D:\Spindle-Mods',
    [string[]]$Mods = @(),
    [switch]$FetchFsrUpstream,
    [string]$CommitMessage = '',
    [switch]$SkipBuild,
    [switch]$SkipTests,
    [switch]$SkipCommit,
    [switch]$SkipPush
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$AllMods = @('fps_unlock', 'freecam', 'team_switch_skip', 'unlock', 'fsr_bridge', 'hello_mod')
$RuntimeModTargets = [ordered]@{
    'fps_unlock'       = 'SpindleSampleFpsUnlock'
    'freecam'          = 'SpindleSampleFreecam'
    'team_switch_skip' = 'SpindleSampleTeamSwitchSkip'
    'unlock'           = 'SpindleSampleUnlock'
}

if ($Mods.Count -eq 0) {
    $SelectedMods = @($AllMods)
} else {
    $SelectedMods = @()
    foreach ($entry in $Mods) {
        foreach ($part in ($entry -split ',')) {
            $name = $part.Trim()
            if (-not $name) { continue }
            if ($AllMods -notcontains $name) {
                throw ("Unknown mod name: " + $name + ". Supported: " + ($AllMods -join ', '))
            }
            if ($SelectedMods -notcontains $name) {
                $SelectedMods += $name
            }
        }
    }
    if ($SelectedMods.Count -eq 0) {
        $SelectedMods = @($AllMods)
    }
}

if (-not (Test-Path -LiteralPath $ModsRepoDir -PathType Container)) {
    throw ("Mods repository directory not found: " + $ModsRepoDir)
}
$ModsRepoDir = (Resolve-Path -LiteralPath $ModsRepoDir).Path

function Find-CMake {
    $cmd = Get-Command cmake -ErrorAction SilentlyContinue
    if ($null -ne $cmd) { return $cmd.Source }

    $candidates = New-Object System.Collections.Generic.List[string]
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path -LiteralPath $vswhere -PathType Leaf) {
        $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if ($LASTEXITCODE -eq 0 -and $vs) {
            $candidates.Add((Join-Path $vs 'Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe'))
        }
    }
    $candidates.Add('C:\Program Files\CMake\bin\cmake.exe')
    $candidates.Add('C:\Program Files (x86)\CMake\bin\cmake.exe')
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
    }
    throw 'cmake.exe not found. Install CMake or Visual Studio C++ Build Tools.'
}

function Assert-CleanModDir([string]$DirPath) {
    $forbidden = @(Get-ChildItem -LiteralPath $DirPath -Recurse -Force | Where-Object {
        $rel = $_.FullName.Substring($DirPath.Length + 1)
        ($_.Extension -match '^\.(pdb|ilk|obj|lib|exp)$') -or
        ($rel -match '(^|[\\/])research([\\/]|$)') -or
        ($rel -match '(^|[\\/])(AGENTS|CLAUDE|GEMINI)\.md$|(^|[\\/])\.(cursorrules|windsurfrules|clinerules)$|(^|[\\/])copilot-instructions\.md$')
    })
    if ($forbidden.Count -gt 0) {
        $list = ($forbidden | ForEach-Object { $_.FullName.Substring($DirPath.Length + 1) }) -join ', '
        throw ('Forbidden artifact detected in mod staging directory ' + $DirPath + ': ' + $list)
    }
}

Write-Host ('=== Spindle Mods Build & Publish Workflow ===')
Write-Host ('Main Repo  : ' + $RepoRoot)
Write-Host ('Mods Repo  : ' + $ModsRepoDir)
Write-Host ('Config     : ' + $Configuration)
Write-Host ('Mods       : ' + ($SelectedMods -join ', '))
Write-Host ''

# 1. Build requested mods
if (-not $SkipBuild) {
    $cmake = Find-CMake
    Write-Host ('[1/5] Using CMake: ' + $cmake)

    $selectedRuntimeTargets = @()
    foreach ($rm in $RuntimeModTargets.Keys) {
        if ($SelectedMods -contains $rm) {
            $selectedRuntimeTargets += $RuntimeModTargets[$rm]
        }
    }
    if ($selectedRuntimeTargets.Count -gt 0) {
        $rtSource = Join-Path $RepoRoot 'src\Spindle.Runtime'
        $rtBuild = Join-Path $RepoRoot 'build\runtime'
        $rtCache = Join-Path $rtBuild 'CMakeCache.txt'
        if (-not (Test-Path -LiteralPath $rtCache -PathType Leaf)) {
            & $cmake -S $rtSource -B $rtBuild -A x64
        } else {
            & $cmake -S $rtSource -B $rtBuild
        }
        if ($LASTEXITCODE -ne 0) { throw ('Runtime CMake configure failed: exit=' + $LASTEXITCODE) }

        # Build requested mod targets plus SpindleStage so dist/mods/* is updated.
        $targets = @($selectedRuntimeTargets) + @('SpindleStage')
        Write-Host ('  Building Runtime mod targets: ' + ($selectedRuntimeTargets -join ', '))
        & $cmake --build $rtBuild --config $Configuration --parallel --target $targets
        if ($LASTEXITCODE -ne 0) { throw ('Runtime mod build failed: exit=' + $LASTEXITCODE) }
    }

    if ($SelectedMods -contains 'fsr_bridge') {
        Write-Host '  Building fsr_bridge host mod...'
        $fsrBuildScript = Join-Path $RepoRoot 'tools\fsr-bridge-host\build.ps1'
        & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $fsrBuildScript -Configuration $Configuration
        if ($LASTEXITCODE -ne 0) { throw ('fsr_bridge host build failed: exit=' + $LASTEXITCODE) }

        $bridgeDllInRepo = Join-Path $ModsRepoDir 'mods\fsr_bridge\Bridge\Dx11FsrBridge.dll'
        $bridgeDllInDist = Join-Path $RepoRoot 'dist\mods\fsr_bridge\Bridge\Dx11FsrBridge.dll'
        if ($FetchFsrUpstream -or ((-not (Test-Path -LiteralPath $bridgeDllInRepo -PathType Leaf)) -and (-not (Test-Path -LiteralPath $bridgeDllInDist -PathType Leaf)))) {
            $fetchScript = Join-Path $ModsRepoDir 'scripts\fetch-fsr-bridge.ps1'
            if (-not (Test-Path -LiteralPath $fetchScript -PathType Leaf)) {
                throw ('Missing fetch-fsr-bridge.ps1: ' + $fetchScript)
            }
            Write-Host '  Fetching upstream Genshin FSR Bridge release...'
            & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $fetchScript -SkipBuild -SpindleRoot $RepoRoot -Configuration $Configuration -InstallDist
            if ($LASTEXITCODE -ne 0) { throw ('fetch-fsr-bridge.ps1 failed: exit=' + $LASTEXITCODE) }
        }
    }

    if ($SelectedMods -contains 'hello_mod') {
        Write-Host '  Building hello_mod sample...'
        $helloSource = Join-Path $RepoRoot 'tools\samples\hello_mod'
        $helloBuild = Join-Path $RepoRoot 'build\hello-mod'
        $helloCache = Join-Path $helloBuild 'CMakeCache.txt'
        if (-not (Test-Path -LiteralPath $helloCache -PathType Leaf)) {
            & $cmake -S $helloSource -B $helloBuild -A x64
        } else {
            & $cmake -S $helloSource -B $helloBuild
        }
        if ($LASTEXITCODE -ne 0) { throw ('hello_mod CMake configure failed: exit=' + $LASTEXITCODE) }
        & $cmake --build $helloBuild --config $Configuration --parallel
        if ($LASTEXITCODE -ne 0) { throw ('hello_mod build failed: exit=' + $LASTEXITCODE) }
    }
} else {
    Write-Host '[1/5] SkipBuild set; using existing dist/mods artifacts.'
}

# 2. Static validation gates
if (-not $SkipTests) {
    Write-Host '[2/5] Running static validation gates...'
    $node = Get-Command node -ErrorAction SilentlyContinue
    if ($null -eq $node) {
        throw 'node.exe not found; required to run unlock-api and ui-schema checks.'
    }
    & $node.Source (Join-Path $RepoRoot 'tests\unlock-api.test.mjs')
    if ($LASTEXITCODE -ne 0) { throw ('unlock-api.test.mjs failed: exit=' + $LASTEXITCODE) }
    & $node.Source (Join-Path $RepoRoot 'tests\ui-schema.test.mjs')
    if ($LASTEXITCODE -ne 0) { throw ('ui-schema.test.mjs failed: exit=' + $LASTEXITCODE) }
} else {
    Write-Host '[2/5] SkipTests set; skipping static gates.'
}

# 3. Sync built packages into D:\Spindle-Mods\mods\
Write-Host '[3/5] Syncing mod packages to D:\Spindle-Mods\mods\...'
$distModsDir = Join-Path $RepoRoot 'dist\mods'
$repoModsDir = Join-Path $ModsRepoDir 'mods'
New-Item -ItemType Directory -Force -Path $repoModsDir | Out-Null

foreach ($mod in $SelectedMods) {
    $srcDir = Join-Path $distModsDir $mod
    $dstDir = Join-Path $repoModsDir $mod
    if (-not (Test-Path -LiteralPath $srcDir -PathType Container)) {
        throw ('Built mod directory missing: ' + $srcDir)
    }

    New-Item -ItemType Directory -Force -Path $dstDir | Out-Null

    if ($mod -eq 'fsr_bridge') {
        $hostFiles = @('fsr_bridge.dll', 'spindle.mod.json', 'spindle.ui.json')
        foreach ($file in $hostFiles) {
            $srcFile = Join-Path $srcDir $file
            if (-not (Test-Path -LiteralPath $srcFile -PathType Leaf)) {
                throw ('Missing expected file for fsr_bridge: ' + $srcFile)
            }
            Copy-Item -LiteralPath $srcFile -Destination (Join-Path $dstDir $file) -Force
        }
        # Copy upstream directories only if dist has them and destination lacks them or -FetchFsrUpstream was requested.
        if ($FetchFsrUpstream) {
            foreach ($sub in @('AMD', 'Bridge')) {
                $srcSub = Join-Path $srcDir $sub
                $dstSub = Join-Path $dstDir $sub
                if (Test-Path -LiteralPath $srcSub -PathType Container) {
                    if (Test-Path -LiteralPath $dstSub) { Remove-Item -LiteralPath $dstSub -Recurse -Force }
                    Copy-Item -LiteralPath $srcSub -Destination $dstSub -Recurse -Force
                }
            }
            $srcRel = Join-Path $srcDir 'release.json'
            if (Test-Path -LiteralPath $srcRel -PathType Leaf) {
                Copy-Item -LiteralPath $srcRel -Destination (Join-Path $dstDir 'release.json') -Force
            }
        }
    } else {
        $allowed = @(($mod + '.dll'), 'spindle.mod.json')
        if (Test-Path -LiteralPath (Join-Path $srcDir 'spindle.ui.json') -PathType Leaf) {
            $allowed += 'spindle.ui.json'
        }
        # Remove stale files not in whitelist
        foreach ($existing in @(Get-ChildItem -LiteralPath $dstDir -Force)) {
            if ($allowed -notcontains $existing.Name) {
                Remove-Item -LiteralPath $existing.FullName -Recurse -Force
            }
        }
        foreach ($file in $allowed) {
            $srcFile = Join-Path $srcDir $file
            if (-not (Test-Path -LiteralPath $srcFile -PathType Leaf)) {
                throw ('Missing expected file for ' + $mod + ': ' + $srcFile)
            }
            Copy-Item -LiteralPath $srcFile -Destination (Join-Path $dstDir $file) -Force
        }
    }

    Assert-CleanModDir $dstDir
    Write-Host ('  synced: mods\' + $mod)
}

# 4. Regenerate and verify manifests & index.json
Write-Host '[4/5] Regenerating manifests and index.json...'
$manifestScript = Join-Path $ModsRepoDir 'scripts\generate-mod-manifests.ps1'
$indexScript = Join-Path $ModsRepoDir 'scripts\generate-mod-index.ps1'
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File $manifestScript -ModsDir $repoModsDir -SpindleRoot $RepoRoot
if ($LASTEXITCODE -ne 0) { throw ('generate-mod-manifests.ps1 failed: exit=' + $LASTEXITCODE) }
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File $manifestScript -ModsDir $repoModsDir -SpindleRoot $RepoRoot -Check
if ($LASTEXITCODE -ne 0) { throw ('generate-mod-manifests.ps1 -Check failed: exit=' + $LASTEXITCODE) }

& powershell.exe -NoProfile -ExecutionPolicy Bypass -File $indexScript -ModsDir $repoModsDir -OutputPath (Join-Path $ModsRepoDir 'index.json')
if ($LASTEXITCODE -ne 0) { throw ('generate-mod-index.ps1 failed: exit=' + $LASTEXITCODE) }
& powershell.exe -NoProfile -ExecutionPolicy Bypass -File $indexScript -ModsDir $repoModsDir -OutputPath (Join-Path $ModsRepoDir 'index.json') -Check
if ($LASTEXITCODE -ne 0) { throw ('generate-mod-index.ps1 -Check failed: exit=' + $LASTEXITCODE) }

# 5. Git commit + push in D:\Spindle-Mods
Write-Host '[5/5] Committing and pushing changes in Spindle-Mods...'
$git = Get-Command git -ErrorAction SilentlyContinue
if ($null -eq $git) {
    throw 'git.exe not found.'
}

& $git.Source -C $ModsRepoDir add -- mods index.json
if ($LASTEXITCODE -ne 0) { throw ('git add failed in ' + $ModsRepoDir) }

& $git.Source -C $ModsRepoDir diff --cached --quiet
$hasChanges = ($LASTEXITCODE -ne 0)
if (-not $hasChanges) {
    Write-Host 'MODS PUBLISH OK: no changes detected in Spindle-Mods; commit/push skipped.'
    exit 0
}

$changedFiles = @(& $git.Source -C $ModsRepoDir diff --cached --name-only)
$changedMods = @($changedFiles | ForEach-Object {
    if ($_ -match '^mods/([^/]+)/') { $Matches[1] }
} | Sort-Object -Unique)

if ($SkipCommit) {
    Write-Host ('MODS STAGED (SkipCommit set): ' + ($changedFiles -join ', '))
    exit 0
}

if ([string]::IsNullOrWhiteSpace($CommitMessage)) {
    $shortSha = ''
    try {
        $shaOut = (& $git.Source -C $RepoRoot rev-parse --short HEAD 2>$null)
        if ($LASTEXITCODE -eq 0 -and $shaOut) {
            $shortSha = ([string]$shaOut).Trim()
        }
    } catch { }
    $modsLabel = if ($changedMods.Count -gt 0) { $changedMods -join ', ' } else { 'index' }
    if ($shortSha -ne '') {
        $CommitMessage = "chore(mods): rebuild & publish $modsLabel (from Spindle@$shortSha)"
    } else {
        $CommitMessage = "chore(mods): rebuild & publish $modsLabel"
    }
}

& $git.Source -C $ModsRepoDir commit -m $CommitMessage
if ($LASTEXITCODE -ne 0) { throw ('git commit failed in ' + $ModsRepoDir) }

if ($SkipPush) {
    Write-Host ('MODS COMMITTED (SkipPush set): ' + $CommitMessage)
    exit 0
}

$branch = ([string](& $git.Source -C $ModsRepoDir rev-parse --abbrev-ref HEAD)).Trim()
if ([string]::IsNullOrWhiteSpace($branch) -or $branch -eq 'HEAD') {
    throw ('Cannot push detached HEAD in ' + $ModsRepoDir)
}

& $git.Source -C $ModsRepoDir push origin $branch
if ($LASTEXITCODE -ne 0) { throw ('git push origin ' + $branch + ' failed in ' + $ModsRepoDir) }

Write-Host ''
Write-Host ('MODS PUBLISH OK: committed & pushed to origin/' + $branch + ' -> ' + $CommitMessage)
