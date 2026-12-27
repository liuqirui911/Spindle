$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
$build = Join-Path $repo 'build\runtime'
$fixtures = Join-Path $build 'fixtures'
$injector = Join-Path $build 'bin\Release\SpindleInjector.exe'
$target = Join-Path $fixtures 'SpindleTestTarget.exe'
$adapterDir = Join-Path $fixtures 'adapters'
$modsDir = Join-Path $fixtures 'mods'
$testDir = Join-Path $fixtures 'test'
$logsDir = Join-Path $testDir 'logs'
$configDir = Join-Path $testDir 'config'
$emptyMods = Join-Path $testDir 'empty-mods'
$goodMappings = Join-Path $fixtures 'mappings'
$badMappings = Join-Path $fixtures 'bad-mappings'
$missingMappings = Join-Path $fixtures 'missing-mappings'
$ambiguousMappings = Join-Path $fixtures 'ambiguous-mappings'
$rvaMappings = Join-Path $fixtures 'rva-mappings'
$mapMappings = Join-Path $fixtures 'map-mappings'
$badMapMappings = Join-Path $fixtures 'bad-map-mappings'
$passiveFixture = Join-Path $fixtures 'passive-mod'

function Assert-True([bool]$condition, [string]$message) {
    if (-not $condition) { throw "ASSERT FAILED: $message" }
}

function Convert-RvaToOffset([byte[]]$bytes, [uint32]$rva) {
    $pe = [BitConverter]::ToUInt32($bytes, 0x3c)
    $numSections = [BitConverter]::ToUInt16($bytes, $pe + 6)
    $optSize = [BitConverter]::ToUInt16($bytes, $pe + 20)
    $opt = $pe + 24
    $sectionOffset = $opt + $optSize
    for ($i = 0; $i -lt $numSections; $i++) {
        $o = $sectionOffset + $i * 40
        $vsize = [BitConverter]::ToUInt32($bytes, $o + 8)
        $va = [BitConverter]::ToUInt32($bytes, $o + 12)
        $rawSize = [BitConverter]::ToUInt32($bytes, $o + 16)
        $rawPtr = [BitConverter]::ToUInt32($bytes, $o + 20)
        $span = [Math]::Max($vsize, $rawSize)
        if ($rva -ge $va -and $rva -lt ($va + $span)) {
            return [int]($rawPtr + ($rva - $va))
        }
    }
    throw "RVA 0x$('{0:X}' -f $rva) not mapped in PE"
}

function Get-PeExport([byte[]]$bytes, [string]$wantedName) {
    $pe = [BitConverter]::ToUInt32($bytes, 0x3c)
    $optSize = [BitConverter]::ToUInt16($bytes, $pe + 20)
    $opt = $pe + 24
    $magic = [BitConverter]::ToUInt16($bytes, $opt)
    if ($magic -ne 0x20b) { throw 'Expected PE32+ executable' }
    $exportRva = [BitConverter]::ToUInt32($bytes, $opt + 112)
    $exportOff = Convert-RvaToOffset $bytes $exportRva
    $numNames = [BitConverter]::ToUInt32($bytes, $exportOff + 24)
    $funcsRva = [BitConverter]::ToUInt32($bytes, $exportOff + 28)
    $namesRva = [BitConverter]::ToUInt32($bytes, $exportOff + 32)
    $ordsRva = [BitConverter]::ToUInt32($bytes, $exportOff + 36)
    $funcsOff = Convert-RvaToOffset $bytes $funcsRva
    $namesOff = Convert-RvaToOffset $bytes $namesRva
    $ordsOff = Convert-RvaToOffset $bytes $ordsRva
    for ($i = 0; $i -lt $numNames; $i++) {
        $nameRva = [BitConverter]::ToUInt32($bytes, $namesOff + $i * 4)
        $nameOff = Convert-RvaToOffset $bytes $nameRva
        $end = $nameOff
        while ($bytes[$end] -ne 0) { $end++ }
        $name = [Text.Encoding]::ASCII.GetString($bytes, $nameOff, $end - $nameOff)
        if ($name -eq $wantedName) {
            $ord = [BitConverter]::ToUInt16($bytes, $ordsOff + $i * 2)
            $rva = [BitConverter]::ToUInt32($bytes, $funcsOff + $ord * 4)
            $off = Convert-RvaToOffset $bytes $rva
            $prologue = (($bytes[$off..($off + 5)] | ForEach-Object { $_.ToString('X2') }) -join ' ')
            return [pscustomobject]@{ Name = $wantedName; Rva = $rva; Prologue = $prologue }
        }
    }
    throw "Export $wantedName not found"
}

function Get-PatternHex([byte[]]$bytes, [int]$offset, [int]$length) {
    return (($bytes[$offset..($offset + $length - 1)] | ForEach-Object { $_.ToString('X2') }) -join ' ')
}

function Write-JsonFile([string]$path, $object) {
    $dir = Split-Path -Parent $path
    if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    $json = $object | ConvertTo-Json -Depth 8
    [IO.File]::WriteAllText($path, $json + [Environment]::NewLine, [Text.UTF8Encoding]::new($false))
}

function New-Request([string]$resultPath, [string]$mappingDir, [string]$mods, [int]$iterations) {
    return [ordered]@{
        schemaVersion = 1
        targetExe = $target
        arguments = @([string]$iterations)
        workingDirectory = $fixtures
        runtimeDir = (Join-Path $build 'bin\Release')
        adapterDir = $adapterDir
        adapterModule = 'SpindleAdapter.Mock.dll'
        modsDir = $mods
        configDir = $configDir
        logDir = $logsDir
        mappingDir = $mappingDir
        resultPath = $resultPath
        gameId = 'mock'
        gameVersion = 'test'
        timeoutMs = 10000
    }
}

Assert-True (Test-Path $injector) "missing injector: $injector"
Assert-True (Test-Path $target) "missing SpindleTestTarget.exe; build Release first"
Assert-True (Test-Path (Join-Path $passiveFixture 'passive_mod.dll')) 'missing passive test mod fixture; build Release first'
New-Item -ItemType Directory -Force -Path $testDir, $logsDir, $configDir, $emptyMods,
    (Join-Path $goodMappings 'mock\test'), (Join-Path $badMappings 'mock\test'),
    (Join-Path $missingMappings 'mock\test'), (Join-Path $ambiguousMappings 'mock\test'),
    (Join-Path $rvaMappings 'mock\test'), (Join-Path $mapMappings 'mock\test'),
    (Join-Path $badMapMappings 'mock\test') | Out-Null

$exeBytes = [IO.File]::ReadAllBytes($target)
$export = Get-PeExport $exeBytes 'MockTick'
$rvaHex = '0x' + $export.Rva.ToString('X')
$exportOff = Convert-RvaToOffset $exeBytes $export.Rva
$mockPattern = Get-PatternHex $exeBytes $exportOff 13
Write-Host ("discovered MockTick rva={0} prologue={1} pattern={2}" -f $rvaHex, $export.Prologue, $mockPattern)

$goodMap = [ordered]@{
    schemaVersion = 2; gameId = 'mock'; gameVersion = 'test'; module = 'SpindleTestTarget.exe'
    targets = @([ordered]@{
        id = 'Mock.Tick'; aliases = @('MockTick'); kind = 'method'; prologue = $export.Prologue; signature = 'void(void*)'
        scan = [ordered]@{ pattern = $mockPattern; resolve = 'direct' }
    })
}
$badMap = [ordered]@{
    schemaVersion = 2; gameId = 'mock'; gameVersion = 'test'; module = 'SpindleTestTarget.exe'
    targets = @([ordered]@{
        id = 'Mock.Tick'; aliases = @('MockTick'); kind = 'method'; prologue = '90 90 90 90 90'; signature = 'void(void*)'
        scan = [ordered]@{ pattern = $mockPattern; resolve = 'direct' }
    })
}
$missingMap = [ordered]@{
    schemaVersion = 2; gameId = 'mock'; gameVersion = 'test'; module = 'SpindleTestTarget.exe'
    targets = @([ordered]@{
        id = 'Mock.Tick'; aliases = @('MockTick'); kind = 'method'; prologue = $export.Prologue; signature = 'void(void*)'
        scan = [ordered]@{ pattern = 'DE AD BE EF 13 37 42 99 5A A5 5A A5'; resolve = 'direct' }
    })
}
$ambiguousMap = [ordered]@{
    schemaVersion = 2; gameId = 'mock'; gameVersion = 'test'; module = 'SpindleTestTarget.exe'
    targets = @([ordered]@{
        id = 'Mock.Tick'; aliases = @('MockTick'); kind = 'method'; prologue = $export.Prologue; signature = 'void(void*)'
        scan = [ordered]@{ pattern = 'CC CC CC CC CC CC CC CC CC CC CC CC CC CC CC CC'; resolve = 'direct' }
    })
}
Write-JsonFile (Join-Path $goodMappings 'mock\test\core.json') $goodMap
Write-JsonFile (Join-Path $badMappings 'mock\test\core.json') $badMap
Write-JsonFile (Join-Path $missingMappings 'mock\test\core.json') $missingMap
$rvaMap = [ordered]@{
    schemaVersion = 2; gameId = 'mock'; gameVersion = 'test'; module = 'SpindleTestTarget.exe'
    targets = @([ordered]@{
        id = 'Mock.Tick'; aliases = @('MockTick'); kind = 'method'; rva = $rvaHex; prologue = $export.Prologue; signature = 'void(void*)'
        scan = [ordered]@{ pattern = $mockPattern; resolve = 'direct' }
    })
}
Write-JsonFile (Join-Path $ambiguousMappings 'mock\test\core.json') $ambiguousMap
Write-JsonFile (Join-Path $rvaMappings 'mock\test\core.json') $rvaMap

# Test 1: injector + runtime + adapter + zero mods (no mapping required).
$m1Result = Join-Path $testDir 'm1.result.json'
$m1Request = Join-Path $testDir 'm1.request.json'
Write-JsonFile $m1Request (New-Request $m1Result (Join-Path $fixtures 'nonexistent-mappings') $emptyMods 15)
$loaderConfigPath = Join-Path $configDir 'loader_ui.txt'
$loaderTemplatePath = Join-Path $repo 'tools\release-template\config\loader_ui.txt'
Remove-Item $loaderConfigPath -Force -ErrorAction SilentlyContinue
Remove-Item (Join-Path $logsDir 'spindle-loader.log') -ErrorAction SilentlyContinue
& $injector --request $m1Request | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 0) "M1 injector exit code $code"
Assert-True (Test-Path -LiteralPath $loaderConfigPath -PathType Leaf) 'M1 default loader_ui.txt created when missing'
Assert-True ([Convert]::ToBase64String([IO.File]::ReadAllBytes($loaderConfigPath)) -eq [Convert]::ToBase64String([IO.File]::ReadAllBytes($loaderTemplatePath))) 'M1 generated loader_ui.txt matches embedded template'
$m1Log = Get-Content -Raw (Join-Path $logsDir 'spindle-loader.log')
Assert-True ($m1Log -match 'created default config loader_ui\.txt') 'M1 default loader config creation logged'
$loaderSentinel = "# user sentinel`ntoggle=PAUSE`nscale=70`nhide_uid=1`n"
[IO.File]::WriteAllText($loaderConfigPath, $loaderSentinel, (New-Object System.Text.UTF8Encoding($false)))
$m1Progress = Join-Path $testDir 'm1.progress.json'
Remove-Item $m1Progress -ErrorAction SilentlyContinue
& $injector --request $m1Request --progress $m1Progress | Out-Null
Assert-True ($LASTEXITCODE -eq 0) 'M1 progress injector exit code'
Assert-True ([IO.File]::ReadAllText($loaderConfigPath) -ceq $loaderSentinel) 'M1 existing loader_ui.txt preserved'
$m1ProgressData = Get-Content -Raw $m1Progress | ConvertFrom-Json
Assert-True ($m1ProgressData.state -eq 'ready' -and $m1ProgressData.index -eq 8 -and $m1ProgressData.percent -eq 100) 'M1 progress final state'
$m1 = Get-Content -Raw $m1Result | ConvertFrom-Json
Assert-True ($m1.ok -eq $true) 'M1 result ok'
Assert-True ($m1.adapter.id -eq 'mock') 'M1 adapter id'
Assert-True ($m1.resumed -eq $true) 'M1 target resumed'
Start-Sleep -Milliseconds 200

# Test 2: mapping + prologue validation + Update hook + two mods with dependency ordering.
$m2Result = Join-Path $testDir 'm2.result.json'
$m2Request = Join-Path $testDir 'm2.request.json'
Write-JsonFile $m2Request (New-Request $m2Result $goodMappings $modsDir 120)
Remove-Item (Join-Path $logsDir 'spindle-loader.log') -ErrorAction SilentlyContinue
& $injector --request $m2Request | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 0) "M2 injector exit code $code"
$m2 = Get-Content -Raw $m2Result | ConvertFrom-Json
Assert-True ($m2.ok -eq $true) 'M2 result ok'
Assert-True ($m2.loadedMods -eq 2) 'M2 loaded 2 mods'
Assert-True ($m2.mods[0].id -eq 'test.mods.dep') 'M2 dependency loaded first'
Assert-True ($m2.mods[1].id -eq 'test.mods.base') 'M2 dependent loaded second'
Start-Sleep -Milliseconds 900
$log = Get-Content -Raw (Join-Path $logsDir 'spindle-loader.log')
Assert-True ($log -match "hook attached: target='Mock.Tick'") 'M2 hook attached log'
Assert-True ($log -match 'test.mods.dep: spindle_main') 'M2 dep mod entry'
Assert-True ($log -match 'test.mods.base: spindle_main') 'M2 base mod entry'
Assert-True ($log -match 'test.mods.base: event=mock:tick tick=1') 'M2 hooked tick event delivered to mod'
Assert-True ($log -match 'test.mods.dep: dep tick hook hit') 'M2 priority chain dep hook fired'
Assert-True ($log -match 'test.mods.base: base tick hook hit') 'M2 priority chain base hook fired'
$pDep = $log.IndexOf('test.mods.dep: dep tick hook hit')
$pBase = $log.IndexOf('test.mods.base: base tick hook hit')
$pEvent = $log.IndexOf('test.mods.base: event=mock:tick tick=1')
Assert-True ($pDep -ge 0 -and $pBase -gt $pDep -and $pEvent -gt $pBase) 'M2 hook chain priority order dep(200) -> base(100) -> event'

# Test 3: tampered mapping prologue must fail before touching target/hook.
$badResult = Join-Path $testDir 'm1-badprologue.result.json'
$badRequest = Join-Path $testDir 'm1-badprologue.request.json'
Write-JsonFile $badRequest (New-Request $badResult $badMappings $emptyMods 10)
Remove-Item $badResult -ErrorAction SilentlyContinue
& $injector --request $badRequest | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 12) "bad prologue exit code expected 12, got $code"
$bad = Get-Content -Raw $badResult | ConvertFrom-Json
Assert-True ($bad.ok -eq $false) 'bad prologue result false'
Assert-True ($bad.stage -eq 'mapping') 'bad prologue stage'
Assert-True ($bad.resumed -eq $false) 'bad prologue target not resumed'
Assert-True ($bad.targetTerminated -eq $true) 'bad prologue target terminated'
Assert-True ($bad.message -match 'prologue mismatch') 'bad prologue message'

# Test 4: signature that matches nothing must fail during mapping validation.
$missingResult = Join-Path $testDir 'm1-missing-signature.result.json'
$missingRequest = Join-Path $testDir 'm1-missing-signature.request.json'
Write-JsonFile $missingRequest (New-Request $missingResult $missingMappings $emptyMods 10)
Remove-Item $missingResult -ErrorAction SilentlyContinue
& $injector --request $missingRequest | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 11) "missing signature exit code expected 11, got $code"
$missing = Get-Content -Raw $missingResult | ConvertFrom-Json
Assert-True ($missing.ok -eq $false) 'missing signature result false'
Assert-True ($missing.stage -eq 'mapping') 'missing signature stage'
Assert-True ($missing.resumed -eq $false) 'missing signature target not resumed'
Assert-True ($missing.targetTerminated -eq $true) 'missing signature target terminated'
Assert-True ($missing.message -match 'signature matched 0') 'missing signature message'

# Test 5: ambiguous signature must fail during mapping validation.
$ambiguousResult = Join-Path $testDir 'm1-ambiguous-signature.result.json'
$ambiguousRequest = Join-Path $testDir 'm1-ambiguous-signature.request.json'
Write-JsonFile $ambiguousRequest (New-Request $ambiguousResult $ambiguousMappings $emptyMods 10)
Remove-Item $ambiguousResult -ErrorAction SilentlyContinue
& $injector --request $ambiguousRequest | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 11) "ambiguous signature exit code expected 11, got $code"
$ambiguous = Get-Content -Raw $ambiguousResult | ConvertFrom-Json
Assert-True ($ambiguous.ok -eq $false) 'ambiguous signature result false'
Assert-True ($ambiguous.stage -eq 'mapping') 'ambiguous signature stage'
Assert-True ($ambiguous.resumed -eq $false) 'ambiguous signature target not resumed'
Assert-True ($ambiguous.targetTerminated -eq $true) 'ambiguous signature target terminated'
Assert-True ($ambiguous.message -match 'ambiguous') 'ambiguous signature message'

# Test 6: schemaVersion 2 must reject a hardcoded rva field even if scan is present.
$rvaResult = Join-Path $testDir 'm1-rva-field.result.json'
$rvaRequest = Join-Path $testDir 'm1-rva-field.request.json'
Write-JsonFile $rvaRequest (New-Request $rvaResult $rvaMappings $emptyMods 10)
Remove-Item $rvaResult -ErrorAction SilentlyContinue
& $injector --request $rvaRequest | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 11) "rva field exit code expected 11, got $code"
$rvaFailure = Get-Content -Raw $rvaResult | ConvertFrom-Json
Assert-True ($rvaFailure.ok -eq $false) 'rva field result false'
Assert-True ($rvaFailure.stage -eq 'mapping') 'rva field stage'
Assert-True ($rvaFailure.resumed -eq $false) 'rva field target not resumed'
Assert-True ($rvaFailure.targetTerminated -eq $true) 'rva field target terminated'
Assert-True ($rvaFailure.message -match 'hardcoded rva') 'rva field message'

# Test 7: full spindle.map lookup through SpindleRuntime (map-only symbol, optional file).
$mapInputDir = Join-Path $testDir 'map-input'
New-Item -ItemType Directory -Force -Path $mapInputDir | Out-Null
Write-JsonFile (Join-Path $mapInputDir 'script.json') ([ordered]@{
    ScriptMethod = @(
        [ordered]@{
            Address = $export.Rva
            Name = 'Mock$$MapProbe'
            Signature = 'void Mock__MapProbe (const MethodInfo* method);'
            TypeSignature = 'vi'
        },
        [ordered]@{
            Address = [uint32]($export.Rva + 8)
            Name = 'Mock$$MapProbe'
            Signature = 'void Mock__MapProbe (Mock_o* __this, int32_t value, const MethodInfo* method);'
            TypeSignature = 'viii'
        }
    )
})
$mapTsv = (@('token','specIndex','declaringType','name','classInstIndex','methodInstIndex','gmpIndex','rva','classArgs','methodArgs') -join [char]9) + [Environment]::NewLine
[IO.File]::WriteAllText((Join-Path $mapInputDir 'generic.tsv'), $mapTsv, [Text.UTF8Encoding]::new($false))
Write-JsonFile (Join-Path $mapInputDir 'targets.json') ([ordered]@{
    schemaVersion = 2; gameId = 'mock'; gameVersion = 'test'; module = 'SpindleTestTarget.exe'; targets = @()
})
$mapFile = Join-Path $mapMappings 'mock\test\spindle.map'
$nodeCmd = Get-Command node -ErrorAction SilentlyContinue
Assert-True ($null -ne $nodeCmd) 'node is required to generate the spindle.map fixture'
& node (Join-Path $repo 'tools\generate-spindle-map.mjs') --script (Join-Path $mapInputDir 'script.json') --generic (Join-Path $mapInputDir 'generic.tsv') --targets (Join-Path $mapInputDir 'targets.json') --out $mapFile --quiet | Out-Null
Assert-True ($LASTEXITCODE -eq 0) "spindle.map fixture generation exit code $LASTEXITCODE"
Write-JsonFile (Join-Path $mapMappings 'mock\test\core.json') $goodMap
$mapResult = Join-Path $testDir 'm1-map.result.json'
$mapRequest = Join-Path $testDir 'm1-map.request.json'
Write-JsonFile $mapRequest (New-Request $mapResult $mapMappings $emptyMods 30)
Remove-Item (Join-Path $logsDir 'spindle-loader.log') -ErrorAction SilentlyContinue
& $injector --request $mapRequest | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 0) "map lookup injector exit code $code"
$mapRun = Get-Content -Raw $mapResult | ConvertFrom-Json
Assert-True ($mapRun.ok -eq $true) 'map lookup result ok'
Start-Sleep -Milliseconds 250
$mapLog = Get-Content -Raw (Join-Path $logsDir 'spindle-loader.log')
Assert-True ($mapLog -match 'spindle\.map loaded: 2 records') 'spindle.map loaded log'
Assert-True ($mapLog -match "mock adapter: map probe resolved address=0x([0-9A-F]+) core=0x\1 signature='' int32=0x[0-9A-F]+ int32Status=0 int32Signature='int32_t' ambiguousStatus=4") 'spindle.map resolve symbol through adapter (empty params, param filter, ambiguity)'

# Test 8: spindle.map module identity mismatch must fail with game-version status 10.
$badMapFile = Join-Path $badMapMappings 'mock\test\spindle.map'
$mapBytes = [IO.File]::ReadAllBytes($mapFile)
for ($i = 0; $i -lt 64; $i++) { $mapBytes[0x158 + $i] = 0 }
$otherName = [Text.Encoding]::ASCII.GetBytes('Other.exe')
$otherName.CopyTo($mapBytes, 0x158)
[IO.File]::WriteAllBytes($badMapFile, $mapBytes)
Write-JsonFile (Join-Path $badMapMappings 'mock\test\core.json') $goodMap
$badMapResult = Join-Path $testDir 'm1-badmap.result.json'
$badMapRequest = Join-Path $testDir 'm1-badmap.request.json'
Write-JsonFile $badMapRequest (New-Request $badMapResult $badMapMappings $emptyMods 10)
& $injector --request $badMapRequest | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 10) "bad map identity exit code expected 10, got $code"
$badMapRun = Get-Content -Raw $badMapResult | ConvertFrom-Json
Assert-True ($badMapRun.ok -eq $false) 'bad map identity result false'
Assert-True ($badMapRun.stage -eq 'mapping') 'bad map identity stage'
Assert-True ($badMapRun.resumed -eq $false) 'bad map identity target not resumed'
Assert-True ($badMapRun.targetTerminated -eq $true) 'bad map identity target terminated'
Assert-True ($badMapRun.message -match "spindle\.map module 'Other.exe' does not match") 'bad map identity message'

# Test 8b: missing exact version falls back to the newest numeric mapping version with WARN.
$fallbackMappings = Join-Path $fixtures 'fallback-mappings'
if (Test-Path $fallbackMappings) { Remove-Item -LiteralPath $fallbackMappings -Recurse -Force }
$fallbackVersions = @('2.0.0', '10.0.0')
foreach ($ver in $fallbackVersions) {
    New-Item -ItemType Directory -Force -Path (Join-Path $fallbackMappings ("mock\" + $ver)) | Out-Null
}
$fallbackCore10 = [ordered]@{
    schemaVersion = 2; gameId = 'mock'; gameVersion = '10.0.0'; module = 'SpindleTestTarget.exe'
    targets = @([ordered]@{
        id = 'Mock.Tick'; aliases = @('MockTick'); kind = 'method'; prologue = $export.Prologue; signature = 'void(void*)'
        scan = [ordered]@{ pattern = $mockPattern; resolve = 'direct' }
    })
}
$fallbackCore2 = [ordered]@{
    schemaVersion = 2; gameId = 'mock'; gameVersion = '2.0.0'; module = 'SpindleTestTarget.exe'
    targets = @([ordered]@{
        id = 'Mock.Tick'; aliases = @('MockTick'); kind = 'method'; prologue = $export.Prologue; signature = 'void(void*)'
        scan = [ordered]@{ pattern = $mockPattern; resolve = 'direct' }
    })
}
Write-JsonFile (Join-Path $fallbackMappings 'mock\10.0.0\core.json') $fallbackCore10
Write-JsonFile (Join-Path $fallbackMappings 'mock\2.0.0\core.json') $fallbackCore2
foreach ($ver in $fallbackVersions) {
    $fallbackTargets = Join-Path $testDir ('fallback-targets-' + $ver + '.json')
    Write-JsonFile $fallbackTargets ([ordered]@{
        schemaVersion = 2; gameId = 'mock'; gameVersion = $ver; module = 'SpindleTestTarget.exe'; targets = @()
    })
    & node (Join-Path $repo 'tools\generate-spindle-map.mjs') --script (Join-Path $mapInputDir 'script.json') --generic (Join-Path $mapInputDir 'generic.tsv') --targets $fallbackTargets --out (Join-Path $fallbackMappings ("mock\" + $ver + '\spindle.map')) --quiet | Out-Null
    Assert-True ($LASTEXITCODE -eq 0) "fallback spindle.map $ver generation exit code $LASTEXITCODE"
}
$fallbackResult = Join-Path $testDir 'm1-fallback.result.json'
$fallbackRequest = Join-Path $testDir 'm1-fallback.request.json'
Write-JsonFile $fallbackRequest (New-Request $fallbackResult $fallbackMappings $emptyMods 10)
Remove-Item (Join-Path $logsDir 'spindle-loader.log') -ErrorAction SilentlyContinue
& $injector --request $fallbackRequest | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 0) "missing-version fallback exit code $code"
$fallbackRun = Get-Content -Raw $fallbackResult | ConvertFrom-Json
Assert-True ($fallbackRun.ok -eq $true) 'missing-version fallback result ok'
Start-Sleep -Milliseconds 250
$fallbackLog = Get-Content -Raw (Join-Path $logsDir 'spindle-loader.log')
Assert-True ($fallbackLog -match '\[WARN\] mapping fallback: requested mock/test core\.json is unavailable or rejected \(not found\); using mock/10\.0\.0') 'missing core mapping fallback WARN'
Assert-True ($fallbackLog -match '\[WARN\] spindle\.map fallback: requested mock/test map is unavailable or rejected \(requested core mapping fell back to 10\.0\.0\); using mock/10\.0\.0') 'missing map fallback WARN'
Assert-True ($fallbackLog -notmatch 'using mock/2\.0\.0') 'fallback must select newest numeric version, not lexical newest'
Assert-True ($fallbackLog -match 'mock adapter: map probe resolved address=0x') 'fallback spindle.map is usable through adapter probe'

# Test 8c: invalid exact core mapping falls back to the newest version instead of aborting.
$coreFallbackMappings = Join-Path $fixtures 'core-fallback-mappings'
if (Test-Path $coreFallbackMappings) { Remove-Item -LiteralPath $coreFallbackMappings -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Join-Path $coreFallbackMappings 'mock\test'), (Join-Path $coreFallbackMappings 'mock\10.0.0') | Out-Null
Write-JsonFile (Join-Path $coreFallbackMappings 'mock\test\core.json') $badMap
Write-JsonFile (Join-Path $coreFallbackMappings 'mock\10.0.0\core.json') $fallbackCore10
Copy-Item (Join-Path $fallbackMappings 'mock\10.0.0\spindle.map') (Join-Path $coreFallbackMappings 'mock\10.0.0\spindle.map')
$coreFallbackResult = Join-Path $testDir 'm1-core-fallback.result.json'
$coreFallbackRequest = Join-Path $testDir 'm1-core-fallback.request.json'
Write-JsonFile $coreFallbackRequest (New-Request $coreFallbackResult $coreFallbackMappings $emptyMods 10)
Remove-Item (Join-Path $logsDir 'spindle-loader.log') -ErrorAction SilentlyContinue
& $injector --request $coreFallbackRequest | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 0) "invalid exact core fallback exit code $code"
$coreFallbackRun = Get-Content -Raw $coreFallbackResult | ConvertFrom-Json
Assert-True ($coreFallbackRun.ok -eq $true) 'invalid exact core fallback result ok'
Start-Sleep -Milliseconds 250
$coreFallbackLog = Get-Content -Raw (Join-Path $logsDir 'spindle-loader.log')
Assert-True ($coreFallbackLog -match '\[WARN\] mapping candidate rejected:') 'invalid exact core candidate WARN'
Assert-True ($coreFallbackLog -match "\[WARN\] mapping fallback: requested mock/test core\.json is unavailable or rejected \(target 'Mock\.Tick': prologue mismatch") 'invalid exact core fallback WARN'
Assert-True ($coreFallbackLog -match '\[WARN\] spindle\.map fallback:.*using mock/10\.0\.0') 'core fallback map follows fallback version'

# Test 8d: rejected exact spindle.map falls back to a newer version and emits WARN.
$mapFallbackMappings = Join-Path $fixtures 'map-fallback-mappings'
if (Test-Path $mapFallbackMappings) { Remove-Item -LiteralPath $mapFallbackMappings -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Join-Path $mapFallbackMappings 'mock\test'), (Join-Path $mapFallbackMappings 'mock\10.0.0') | Out-Null
Write-JsonFile (Join-Path $mapFallbackMappings 'mock\test\core.json') $goodMap
Write-JsonFile (Join-Path $mapFallbackMappings 'mock\10.0.0\core.json') $fallbackCore10
[IO.File]::WriteAllBytes((Join-Path $mapFallbackMappings 'mock\test\spindle.map'), [IO.File]::ReadAllBytes($badMapFile))
Copy-Item (Join-Path $fallbackMappings 'mock\10.0.0\spindle.map') (Join-Path $mapFallbackMappings 'mock\10.0.0\spindle.map')
$mapFallbackResult = Join-Path $testDir 'm1-map-fallback.result.json'
$mapFallbackRequest = Join-Path $testDir 'm1-map-fallback.request.json'
Write-JsonFile $mapFallbackRequest (New-Request $mapFallbackResult $mapFallbackMappings $emptyMods 10)
Remove-Item (Join-Path $logsDir 'spindle-loader.log') -ErrorAction SilentlyContinue
& $injector --request $mapFallbackRequest | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 0) "rejected exact map fallback exit code $code"
$mapFallbackRun = Get-Content -Raw $mapFallbackResult | ConvertFrom-Json
Assert-True ($mapFallbackRun.ok -eq $true) 'rejected exact map fallback result ok'
Start-Sleep -Milliseconds 250
$mapFallbackLog = Get-Content -Raw (Join-Path $logsDir 'spindle-loader.log')
Assert-True ($mapFallbackLog -match '\[WARN\] spindle\.map candidate rejected:') 'rejected exact map candidate WARN'
Assert-True ($mapFallbackLog -match "\[WARN\] spindle\.map fallback: requested mock/test map is unavailable or rejected \(spindle\.map module 'Other\.exe' does not match main module 'SpindleTestTarget\.exe'\); using mock/10\.0\.0") 'rejected exact map fallback WARN'
Assert-True ($mapFallbackLog -match 'mock adapter: map probe resolved address=0x') 'fallback map after rejection is usable through adapter probe'

# Test 9: unsatisfied mod version constraints are warnings for passive mods.
$mismatchPassiveMods = Join-Path $testDir 'mods-mismatch-passive'
$passiveModDir = Join-Path $mismatchPassiveMods 'test.mods.passive'
New-Item -ItemType Directory -Force -Path $passiveModDir | Out-Null
Copy-Item (Join-Path $passiveFixture 'passive_mod.dll') (Join-Path $passiveModDir 'passive_mod.dll') -Force
Write-JsonFile (Join-Path $passiveModDir 'spindle.mod.json') ([ordered]@{
    schemaVersion = 1
    id = 'test.mods.passive'
    version = '1.0.0'
    entry = 'passive_mod.dll'
    dependencies = [ordered]@{
        spindle = '>=9.0.0'
        mock = '9.9.*'
    }
})
$legacyModDir = Join-Path $mismatchPassiveMods 'test.mods.legacy'
New-Item -ItemType Directory -Force -Path $legacyModDir | Out-Null
Copy-Item (Join-Path $passiveFixture 'passive_mod.dll') (Join-Path $legacyModDir 'passive_mod.dll') -Force
Write-JsonFile (Join-Path $legacyModDir 'spindle.mod.json') ([ordered]@{
    schemaVersion = 1
    id = 'test.mods.legacy'
    version = '1.0.0'
    entry = 'passive_mod.dll'
    dependencies = [ordered]@{
        spindle = '>=0.1.0'
        'test.mods.passive' = '>=2.0.0'
    }
})
$mismatchPassiveResult = Join-Path $testDir 'm3-mismatch-passive.result.json'
$mismatchPassiveRequest = Join-Path $testDir 'm3-mismatch-passive.request.json'
Write-JsonFile $mismatchPassiveRequest (New-Request $mismatchPassiveResult $goodMappings $mismatchPassiveMods 30)
Remove-Item (Join-Path $logsDir 'spindle-loader.log') -ErrorAction SilentlyContinue
& $injector --request $mismatchPassiveRequest | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 0) "mismatch passive injector exit code $code"
$mismatchPassive = Get-Content -Raw $mismatchPassiveResult | ConvertFrom-Json
Assert-True ($mismatchPassive.ok -eq $true) 'mismatch passive result ok'
Assert-True ($mismatchPassive.loadedMods -eq 2) 'mismatch passive loaded 2 mods'
Assert-True ($mismatchPassive.mods[0].id -eq 'test.mods.passive') 'mismatch passive mod loaded first'
Assert-True ($mismatchPassive.mods[1].id -eq 'test.mods.legacy') 'mismatch dependent mod loaded after dependency despite version warning'
Start-Sleep -Milliseconds 250
$mismatchLog = Get-Content -Raw (Join-Path $logsDir 'spindle-loader.log')
Assert-True ($mismatchLog -match "mod version mismatch: mod 'test\.mods\.passive' requires spindle >=9\.0\.0, runtime is 0\.1\.0; loading anyway \(hook_attach disabled\)") 'spindle version mismatch warning'
Assert-True ($mismatchLog -match "mod version mismatch: mod 'test\.mods\.passive' requires mock 9\.9\.\*, adapter is test; loading anyway \(hook_attach disabled\)") 'adapter version mismatch warning'
Assert-True ($mismatchLog -match "mod version mismatch: mod 'test\.mods\.legacy' requires test\.mods\.passive >=2\.0\.0, found 1\.0\.0; loading anyway \(hook_attach disabled\)") 'mod dependency version mismatch warning'
Assert-True ($mismatchLog -match 'mod loaded: id=test\.mods\.passive .*version mismatch; hook_attach disabled') 'mismatch mod loaded with warning marker'
Assert-True ($mismatchLog -match 'test\.mods\.passive: spindle_main') 'mismatch passive mod entrypoint ran'

# Test 10: a version-mismatched mod may not hook game code; loader aborts initialization.
$mismatchHookMods = Join-Path $testDir 'mods-mismatch-hook'
$mismatchHookModDir = Join-Path $mismatchHookMods 'test.mods.base'
New-Item -ItemType Directory -Force -Path $mismatchHookModDir | Out-Null
Copy-Item (Join-Path $modsDir 'test.mods.base\base_mod.dll') (Join-Path $mismatchHookModDir 'base_mod.dll') -Force
Write-JsonFile (Join-Path $mismatchHookModDir 'spindle.mod.json') ([ordered]@{
    schemaVersion = 1
    id = 'test.mods.base'
    version = '1.0.0'
    entry = 'base_mod.dll'
    dependencies = [ordered]@{
        spindle = '>=0.1.0'
        mock = '9.9.*'
    }
})
$mismatchHookResult = Join-Path $testDir 'm3-mismatch-hook.result.json'
$mismatchHookRequest = Join-Path $testDir 'm3-mismatch-hook.request.json'
Write-JsonFile $mismatchHookRequest (New-Request $mismatchHookResult $goodMappings $mismatchHookMods 30)
Remove-Item (Join-Path $logsDir 'spindle-loader.log') -ErrorAction SilentlyContinue
& $injector --request $mismatchHookRequest | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 17) "mismatch hook exit code expected 17, got $code"
$mismatchHook = Get-Content -Raw $mismatchHookResult | ConvertFrom-Json
Assert-True ($mismatchHook.ok -eq $false) 'mismatch hook result false'
Assert-True ($mismatchHook.stage -eq 'mods') 'mismatch hook stage'
Assert-True ($mismatchHook.statusCode -eq 17) 'mismatch hook status code'
Assert-True ($mismatchHook.resumed -eq $false) 'mismatch hook target not resumed'
Assert-True ($mismatchHook.targetTerminated -eq $true) 'mismatch hook target terminated'
Assert-True ($mismatchHook.message -match "attempted hook_attach") 'mismatch hook failure message'
$mismatchHookLog = Get-Content -Raw (Join-Path $logsDir 'spindle-loader.log')
Assert-True ($mismatchHookLog -match "mod version mismatch: mod 'test\.mods\.base' requires mock 9\.9\.\*") 'mismatch hook warning logged first'
Assert-True ($mismatchHookLog -match "hook rejected: mod 'test\.mods\.base' has an unsatisfied version constraint") 'mismatch hook rejected log'
Assert-True ($mismatchHookLog -match 'test\.mods\.base: hook_attach status=17') 'mod observed dependency error from hook_attach'

# Test 11: a missing mod dependency is still a structural error, not a warning.
$missingDepMods = Join-Path $testDir 'mods-missing-dep'
$missingDepModDir = Join-Path $missingDepMods 'test.mods.passive'
New-Item -ItemType Directory -Force -Path $missingDepModDir | Out-Null
Copy-Item (Join-Path $passiveFixture 'passive_mod.dll') (Join-Path $missingDepModDir 'passive_mod.dll') -Force
Write-JsonFile (Join-Path $missingDepModDir 'spindle.mod.json') ([ordered]@{
    schemaVersion = 1
    id = 'test.mods.passive'
    version = '1.0.0'
    entry = 'passive_mod.dll'
    dependencies = [ordered]@{
        spindle = '>=0.1.0'
        'test.mods.missing' = '>=1.0.0'
    }
})
$missingDepResult = Join-Path $testDir 'm3-missing-dep.result.json'
$missingDepRequest = Join-Path $testDir 'm3-missing-dep.request.json'
Write-JsonFile $missingDepRequest (New-Request $missingDepResult $goodMappings $missingDepMods 30)
& $injector --request $missingDepRequest | Out-Null
$code = $LASTEXITCODE
Assert-True ($code -eq 17) "missing dependency exit code expected 17, got $code"
$missingDep = Get-Content -Raw $missingDepResult | ConvertFrom-Json
Assert-True ($missingDep.ok -eq $false) 'missing dependency result false'
Assert-True ($missingDep.stage -eq 'mods') 'missing dependency stage'
Assert-True ($missingDep.message -match "depends on missing mod 'test\.mods\.missing'") 'missing dependency message'
Assert-True ($missingDep.resumed -eq $false -and $missingDep.targetTerminated -eq $true) 'missing dependency target not resumed and terminated'

# Test 12: embedded default configs in Runtime/mod DLLs and plugin init behavior.
$configDefaultsExe = Join-Path $fixtures 'SpindleTestConfigDefaults.exe'
Assert-True (Test-Path -LiteralPath $configDefaultsExe -PathType Leaf) 'missing SpindleTestConfigDefaults.exe; build Release first'
$templateConfigRoot = Join-Path $repo 'tools\release-template\config'
$configDefaultsArgs = @(
    (Join-Path $build 'bin\Release\SpindleRuntime.dll'),
    (Join-Path $templateConfigRoot 'loader_ui.txt'),
    (Join-Path $build 'mods\fps_unlock\Release\fps_unlock.dll'),
    (Join-Path $templateConfigRoot 'mods\spindle.sample.fps_unlock\fps_unlock.txt'),
    (Join-Path $build 'mods\freecam\Release\freecam.dll'),
    (Join-Path $templateConfigRoot 'mods\spindle.sample.freecam\freecam.txt'),
    (Join-Path $build 'mods\unlock\Release\unlock.dll'),
    (Join-Path $templateConfigRoot 'mods\spindle.unlock\unlock.txt')
)
& $configDefaultsExe @configDefaultsArgs
Assert-True ($LASTEXITCODE -eq 0) "config defaults test exit code $LASTEXITCODE"

Write-Host 'SMOKE PASS: M1 injection, M2 signature-scanned hook chain, spindle.map lookup/identity rejection, newest-version mapping/map fallback warning, not-found/ambiguous/prologue/rva-field rejection, mod version warning/passive load/hook rejection/missing dependency, embedded default config seeding'
exit 0
