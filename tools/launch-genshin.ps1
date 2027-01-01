param(
    [string]$GameDir = 'D:\Program Files\miHoYo Launcher\games\Genshin Impact Game',
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot),
    [string]$RequestPath = '',
    [switch]$PrepareOnly
)

$ErrorActionPreference = 'Stop'
if ([string]::IsNullOrWhiteSpace($RequestPath)) {
    $RequestPath = Join-Path $RepoRoot 'out\genshin\launch.request.json'
}
$requestDir = Split-Path -Parent $RequestPath
if (-not (Test-Path $requestDir)) { New-Item -ItemType Directory -Force -Path $requestDir | Out-Null }

$dist = Join-Path $RepoRoot 'dist'
$targetExe = Join-Path $GameDir 'YuanShen.exe'
if (-not (Test-Path -LiteralPath $targetExe)) {
    $targetExe = Join-Path $GameDir 'GenshinImpact.exe'
}
$injector = Join-Path $dist 'bin\SpindleInjector.exe'
if (-not (Test-Path -LiteralPath $targetExe)) { throw "YuanShen.exe / GenshinImpact.exe not found: $GameDir" }
if (-not (Test-Path -LiteralPath $injector)) { throw "SpindleInjector.exe not found: $injector (build Release first)" }

$resultPath = Join-Path $requestDir 'launch.result.json'
$request = [ordered]@{
    schemaVersion = 1
    targetExe = $targetExe
    arguments = @()
    workingDirectory = $GameDir
    runtimeDir = (Join-Path $dist 'bin')
    adapterDir = (Join-Path $dist 'adapters\genshin')
    adapterModule = 'SpindleAdapter.Genshin.dll'
    modsDir = (Join-Path $dist 'mods')
    configDir = (Join-Path $dist 'config')
    logDir = (Join-Path $dist 'logs')
    mappingDir = (Join-Path $dist 'mappings')
    resultPath = $resultPath
    gameId = 'genshin'
    gameVersion = '7.3.0'
    timeoutMs = 30000
}
$json = $request | ConvertTo-Json -Depth 8
[IO.File]::WriteAllText($RequestPath, $json + [Environment]::NewLine, [Text.UTF8Encoding]::new($false))
Write-Host "request: $RequestPath"
Write-Host "result:  $resultPath"
if ($PrepareOnly) { exit 0 }

Remove-Item -LiteralPath $resultPath -ErrorAction SilentlyContinue
Write-Host 'launching SpindleInjector (the injector self-elevates on UAC when the target requires it)...'
& $injector --request $RequestPath
$code = $LASTEXITCODE
Write-Host "injector exit code: $code"
if (Test-Path -LiteralPath $resultPath) {
    $result = Get-Content -Raw -LiteralPath $resultPath | ConvertFrom-Json
    Write-Host ("ok={0} status={1} stage={2} pid={3} adapter={4} mods={5}" -f $result.ok, $result.status, $result.stage, $result.pid, $result.adapter.id, $result.loadedMods)
    if (-not $result.ok) { Write-Host ("message: " + $result.message) }
}
exit $code
