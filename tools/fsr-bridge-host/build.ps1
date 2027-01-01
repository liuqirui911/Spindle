<#
.SYNOPSIS
Builds the Spindle FSR Bridge host mod DLL into the main repository dist directory.
#>
[CmdletBinding()]
param(
    [string]$Configuration = 'Release',
    [switch]$Clean
)

$ErrorActionPreference = 'Stop'

$sourceRoot = $PSScriptRoot
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$buildDir = Join-Path $repoRoot 'build\fsr-bridge-host'
$distDir = Join-Path $repoRoot 'dist\mods\fsr_bridge'

function Find-CMake {
    $cmd = Get-Command cmake -ErrorAction SilentlyContinue
    if ($null -ne $cmd) { return $cmd.Source }

    $candidates = New-Object System.Collections.Generic.List[string]
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path $vswhere) {
        $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if ($LASTEXITCODE -eq 0 -and $vs) {
            $candidates.Add((Join-Path $vs 'Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe'))
        }
    }
    $candidates.Add('C:\Program Files\CMake\bin\cmake.exe')
    $candidates.Add('C:\Program Files (x86)\CMake\bin\cmake.exe')
    foreach ($candidate in $candidates) {
        if (Test-Path $candidate) { return $candidate }
    }
    throw 'cmake.exe not found. Install CMake or Visual Studio C++ Build Tools.'
}

if ($Clean) {
    if (Test-Path $buildDir) { Remove-Item -Recurse -Force $buildDir }
}

$cmake = Find-CMake
$cache = Join-Path $buildDir 'CMakeCache.txt'
if (-not (Test-Path $cache)) {
    & $cmake -S $sourceRoot -B $buildDir -A x64
} else {
    & $cmake -S $sourceRoot -B $buildDir
}
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

& $cmake --build $buildDir --config $Configuration --parallel
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$expected = @('fsr_bridge.dll', 'spindle.mod.json', 'spindle.ui.json')
$missing = @()
foreach ($name in $expected) {
    $full = Join-Path $distDir $name
    if (Test-Path -LiteralPath $full -PathType Leaf) {
        Write-Host ("  {0,-24} {1,8} bytes" -f $name, (Get-Item -LiteralPath $full).Length)
    } else {
        $missing += $name
    }
}
if ($missing.Count -gt 0) {
    Write-Error ("FSR Bridge host build finished but staged files are missing: " + ($missing -join ', '))
    exit 1
}
Write-Host "FSR Bridge host build OK ($Configuration): $distDir"
