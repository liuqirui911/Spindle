$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
$launcher = Join-Path $repo 'build\runtime\bin\Release\SpindleLauncher.exe'
Add-Type -AssemblyName System.Drawing

function Assert-True([bool]$condition, [string]$message) {
    if (-not $condition) { throw "ASSERT FAILED: $message" }
}

Assert-True (Test-Path -LiteralPath $launcher -PathType Leaf) "missing launcher: $launcher"

# 1. Native windowed subsystem, not the old console black box.
$bytes = [IO.File]::ReadAllBytes($launcher)
$pe = [BitConverter]::ToInt32($bytes, 0x3C)
$magic = [BitConverter]::ToUInt16($bytes, $pe + 24)
Assert-True ($magic -eq 0x20B) 'SpindleLauncher.exe must be PE32+'
$subsystem = [BitConverter]::ToUInt16($bytes, $pe + 24 + 68)
Assert-True ($subsystem -eq 2) "SpindleLauncher.exe subsystem should be GUI (2), got $subsystem"

# 2. Offscreen GDI+ renderer snapshots for all four window phases.
$temp = Join-Path ([IO.Path]::GetTempPath()) ('spindle-launcher-test-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $temp | Out-Null
try {
    $states = @{
        checking   = @{ bar = @(3, 135, 138); error = $false }
        injecting  = @{ bar = @(4, 151, 153); error = $false }
        completing = @{ bar = @(2, 125, 127); error = $false }
        error      = @{ bar = @(197, 31, 80); error = $true }
    }
    foreach ($state in $states.Keys) {
        $png = Join-Path $temp ($state + '.png')
        $proc = Start-Process -FilePath $launcher -ArgumentList @('--ui-snapshot', $state, $png, '--ui-scale', '200') -Wait -PassThru -WindowStyle Hidden
        Assert-True ($proc.ExitCode -eq 0) "snapshot $state exit code $($proc.ExitCode)"
        Assert-True (Test-Path -LiteralPath $png -PathType Leaf) "snapshot $state was not written"
        $bitmap = New-Object System.Drawing.Bitmap($png)
        try {
            Assert-True ($bitmap.Width -eq 848 -and $bitmap.Height -eq 562) "snapshot $state has wrong dimensions $($bitmap.Width)x$($bitmap.Height)"
            $bg = $bitmap.GetPixel(400, 250)
            Assert-True ($bg.A -eq 255 -and $bg.R -ge 8 -and $bg.R -le 40 -and $bg.G -ge 8 -and $bg.G -le 40 -and $bg.B -ge 8 -and $bg.B -le 40) "snapshot $state card surface pixel unexpected: $($bg.R),$($bg.G),$($bg.B),$($bg.A)"
            $bar = $bitmap.GetPixel(300, 365)
            Assert-True ($bar.A -eq 255) "snapshot $state progress pixel should be opaque"
            if ($states[$state].error) {
                Assert-True ($bar.R -gt 150 -and $bar.G -lt 90 -and $bar.B -gt 40) "snapshot $state progress bar should be error red, got $($bar.R),$($bar.G),$($bar.B)"
                $button = $bitmap.GetPixel(578, 414)
                Assert-True ($button.A -eq 255 -and $button.R -lt 30 -and $button.G -gt 70 -and $button.B -gt 70) "snapshot $state Retry button should be teal, got $($button.R),$($button.G),$($button.B)"
            } else {
                Assert-True ($bar.R -lt 60 -and $bar.G -gt 90 -and $bar.B -gt 90) "snapshot $state progress bar should be teal, got $($bar.R),$($bar.G),$($bar.B)"
            }
        } finally {
            $bitmap.Dispose()
        }
    }
} finally {
    Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host 'LAUNCHER UI TEST PASS: GUI subsystem window, four GDI+ render states, Retry button'
