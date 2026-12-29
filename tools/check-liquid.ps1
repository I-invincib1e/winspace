# Invoked by private-m5.py only. All window messages target the test process.
param(
    [Parameter(Mandatory=$true)][string]$Executable,
    [ValidateSet(96,120,144)][int]$Dpi = 120
)
$ErrorActionPreference = 'Stop'
if (!$env:INV_M5_DESKTOP) { throw 'Launch through private-m5.py' }
python -B (Join-Path $PSScriptRoot 'private-m5.py') --verify
if ($LASTEXITCODE) { throw 'Expected a private desktop' }

Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class LiquidProbe {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern IntPtr FindWindowW(string cls, IntPtr name);
    [DllImport("user32.dll")]
    public static extern int GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32.dll")]
    public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")]
    public static extern IntPtr WindowFromPoint(System.Drawing.Point p);
    [DllImport("user32.dll")]
    public static extern IntPtr SendMessageTimeoutW(IntPtr h, int msg, IntPtr wp, IntPtr lp,
        uint flags, uint timeout, out IntPtr result);
}
'@ -ReferencedAssemblies System.Drawing
[void][LiquidProbe]::SetThreadDpiAwarenessContext(-4)
$type = [System.Windows.Automation.AutomationElement]
$cache = [System.Windows.Automation.CacheRequest]::new()
foreach ($prop in @($type::NameProperty, $type::BoundingRectangleProperty, $type::IsEnabledProperty)) {
    $cache.Add($prop)
}
function Test-Owner {
    $owner = 0
    [void][LiquidProbe]::GetWindowThreadProcessId($hw, [ref]$owner)
    return $owner -eq $app.Id
}
function Read-Controls {
    $scope = $cache.Activate()
    try {
        $buttons = @{}
        foreach ($item in $root.FindAll([System.Windows.Automation.TreeScope]::Children,
            [System.Windows.Automation.Condition]::TrueCondition)) {
            $button = $item.Cached
            if ($button.IsEnabled) {
                $buttons.Add($button.Name, $button.BoundingRectangle)
            }
        }
        return $buttons
    } finally { $scope.Dispose() }
}
function Wait-Control([string]$Name) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    do {
        $buttons = Read-Controls
        if ($buttons.ContainsKey($Name)) { return $buttons[$Name] }
        Start-Sleep -Milliseconds 20
    } while ($watch.ElapsedMilliseconds -lt 2500)
    throw "Missing $Name. Available actions $($buttons.Keys -join ', ')"
}
function Test-Hit([int]$X, [int]$Y) {
    [LiquidProbe]::WindowFromPoint([Drawing.Point]::new($X, $Y)) -eq $hw
}
function Send-Local([int]$Message, [int]$X, [int]$Y) {
    if (!(Test-Owner)) { throw 'Lost test window' }
    $shell = $root.Current.BoundingRectangle
    $point = (([int]($Y - $shell.Top)) -shl 16) -bor ([int]($X - $shell.Left) -band 65535)
    $result = [IntPtr]::Zero
    if (![LiquidProbe]::SendMessageTimeoutW($hw, $Message, [int]($Message -eq 513),
        $point, 2, 2000, [ref]$result)) { throw 'Local message failed' }
}
function Move-Local([int]$X, [int]$Y) {
    if (Test-Hit $X $Y) { Send-Local 512 $X $Y }
    else { Send-Local 675 0 0 } # WM_MOUSELEAVE
}
function Invoke-Control([string]$Name) {
    $box = Wait-Control $Name
    $x = [int]($box.Left + $box.Width / 2)
    $y = [int]($box.Top + $box.Height / 2)
    if (!(Test-Hit $x $y)) { throw "Unreachable $Name" }
    Move-Local $x $y
    Send-Local 513 $x $y
    Send-Local 514 $x $y
}
function Get-Split {
    $box = $root.Current.BoundingRectangle
    $y = [int]($box.Top + 38 * $Dpi / 96)
    $edges = @()
    $inside = $false
    for ($x = [int]$box.Left; $x -lt $box.Right; $x++) {
        $hit = Test-Hit $x $y
        if ($hit -ne $inside) { $edges += $x; $inside = $hit }
    }
    if ($edges.Count -ne 4) { throw "Expected two hit regions, got $($edges.Count) edges" }
    return @{
        y = $y
        gap = [int](($edges[1] + $edges[2] - 1) / 2)
        timer = [int](($edges[2] + $edges[3]) / 2)
        width = $edges[2] - $edges[1]
    }
}
function Test-Merge {
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    $first = $null
    $positions = @{}
    $samples = 0
    do {
        $before = $root.Current.BoundingRectangle
        try { $buttons = Read-Controls }
        catch [System.Windows.Automation.ElementNotAvailableException] { continue }
        $after = $root.Current.BoundingRectangle
        if ($before -ne $after) { continue } # UIA crossed a submitted frame
        if (!$buttons.ContainsKey('Pause media')) { throw 'Lost player during merge' }
        if ($buttons.ContainsKey('Dismiss focus completion')) {
            if (!$first) { $first = [Diagnostics.Stopwatch]::StartNew() }
            if ($buttons.ContainsKey('Pause focus timer') -or $buttons.ContainsKey('Cancel focus timer')) {
                throw 'Expired timer actions remained accessible'
            }
            foreach ($rect in $buttons.Values) {
                if ($rect.IsEmpty -or $rect.Width -le 0 -or $rect.Height -le 0 -or !$after.Contains($rect)) {
                    throw 'UIA control outside window'
                }
                $cx = [int]($rect.Left + $rect.Width / 2)
                $cy = [int]($rect.Top + $rect.Height / 2)
                if (!(Test-Hit $cx $cy) -and $after -eq $root.Current.BoundingRectangle) {
                    throw 'UIA center in transparent area'
                }
            }
            $positions[$buttons['Dismiss focus completion'].ToString()] = $true
            $samples++
        }
        Start-Sleep -Milliseconds 5
    } while ($deadline.Elapsed.TotalSeconds -lt 9 -and (!$first -or $first.ElapsedMilliseconds -lt 900))
    if ($positions.Count -lt 2) { throw 'No moving completion bounds observed' }
    Write-Host "Merge checked $samples UIA samples, $($positions.Count) distinct Done rectangles"
}
$target = Join-Path (Split-Path -Parent $PSScriptRoot) 'target'
$local = Join-Path $target ('liquid-test-' + [guid]::NewGuid())
[void][IO.Directory]::CreateDirectory($local)
$start = [Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $Executable).Path)
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.RedirectStandardInput = $start.RedirectStandardError = $true
$start.EnvironmentVariables['LOCALAPPDATA'] = $local
$start.Arguments = '--test-desktop --test-focus-5m --liquid --profile --profile-stdin'
$app = [Diagnostics.Process]::Start($start)
$trace = $app.StandardError.ReadToEndAsync()
try {
    for ($i=0; $i -lt 80; $i++) {
        $hw = [LiquidProbe]::FindWindowW('InvIsland', [IntPtr]::Zero)
        if ((Test-Owner) -or $app.HasExited) { break }
        Start-Sleep -Milliseconds 50
    }
    if (!(Test-Owner)) { throw 'Missing island on private desktop' }
    Start-Sleep -Milliseconds 500
    $root = $type::FromHandle($hw)
    if ($root.Current.ProcessId -ne $app.Id) { throw 'Unexpected provider' }
    $app.StandardInput.WriteLine("dpi $Dpi")
    $app.StandardInput.WriteLine('track 1 1 1 1')
    [void](Wait-Control 'Pause media')
    Start-Sleep -Milliseconds 900
    $shell = $root.Current.BoundingRectangle
    Move-Local ($shell.Left + $shell.Width/2) ($shell.Top + $shell.Height/2)
    Start-Sleep -Milliseconds 125
    if ((Read-Controls).ContainsKey('Start 5 minute focus timer')) { throw 'Early player hover' }
    [void](Wait-Control 'Start 5 minute focus timer')
    Start-Sleep -Milliseconds 800
    Write-Host "DPI $Dpi player dwell passed"
    $timer = [Diagnostics.Stopwatch]::StartNew()
    Invoke-Control 'Start 5 minute focus timer'
    Start-Sleep -Milliseconds 900
    $split = Get-Split
    Move-Local $split.gap $split.y
    Start-Sleep -Milliseconds 110
    if (!(Read-Controls).ContainsKey('Previous track')) { throw 'Premature collapse in gap' }
    Move-Local $split.timer $split.y
    [void](Wait-Control 'Pause focus timer')
    Start-Sleep -Milliseconds 850
    if ((Read-Controls).ContainsKey('Previous track')) { throw 'Player still expanded' }
    Write-Host "Crossed $($split.width) px click-through gap, independent timer opened"
    Move-Local 0 0
    Start-Sleep -Milliseconds 160
    if (!(Read-Controls).ContainsKey('Pause focus timer')) { throw 'Early timer collapse' }
    Start-Sleep -Milliseconds 1100
    if ((Read-Controls).ContainsKey('Pause focus timer')) { throw 'Timer stayed open' }
    $split = Get-Split
    Move-Local $split.timer $split.y
    Start-Sleep -Milliseconds 125
    if ((Read-Controls).ContainsKey('Pause focus timer')) { throw 'Early timer hover' }
    [void](Wait-Control 'Pause focus timer')
    Start-Sleep -Milliseconds 850
    $timer.Stop()
    Invoke-Control 'Pause focus timer'
    [void](Wait-Control 'Resume focus timer')
    Start-Sleep -Milliseconds 650
    $paused = $root.Current.Name
    Start-Sleep -Milliseconds 1150
    if ($paused -ne $root.Current.Name) { throw 'Countdown moved while paused' }
    $timer.Start()
    Invoke-Control 'Resume focus timer'
    [void](Wait-Control 'Pause focus timer')
    Start-Sleep -Milliseconds 1250
    Write-Host 'Timer dwell, leave grace, pause and resume passed'
    Write-Host 'Waiting for real five-minute expiry'
    Start-Sleep -Milliseconds ([Math]::Max(0, 298000 - [int]$timer.ElapsedMilliseconds))
    Test-Merge
    if ($root.Current.Name -notmatch 'Focus complete') { throw 'Missing completion announcement' }
    Invoke-Control 'Dismiss focus completion'
    Move-Local 0 0
    Start-Sleep -Milliseconds 1400
    $buttons = Read-Controls
    if (!$buttons.ContainsKey('Pause media') -or $buttons.ContainsKey('Dismiss focus completion') -or
        $buttons.ContainsKey('Pause focus timer') -or $buttons.ContainsKey('Previous track') -or
        $root.Current.Name -match 'Focus complete') {
        throw 'Did not return to compact music'
    }
    $app.StandardInput.WriteLine('clear_media')
    Start-Sleep -Milliseconds 2000
    if ((Read-Controls).Count -ne 0) { throw 'Expected dormant island' }
} finally {
    if (!$app.HasExited) {
        $app.StandardInput.WriteLine('quit')
        if (!$app.WaitForExit(3000)) { $app.Kill(); $app.WaitForExit() }
    }
    $exitCode = $app.ExitCode
    $app.Dispose()
}
if ($exitCode) { throw 'Error during shutdown' }
$rows = $trace.Result -split '\r?\n' | Where-Object { $_ -match '^profile(_hdr)?,' } | ConvertFrom-Csv
$frames = @($rows | Where-Object { $_.dpi -eq $Dpi -and $_.reason -eq 1 })
if (!$frames.Count -or $rows[-1].anim -ne '0' -or $rows[-1].view -ne '1') {
    throw 'Missing profile frames or idle did not settle'
}
foreach ($key in 'total_us','raster_us','submit_us','uia_us') {
    $values = @($frames | ForEach-Object { [int]$_.$key } | Sort-Object)
    $p50 = $values[[Math]::Floor($values.Count * 0.50)]
    $p95 = $values[[Math]::Floor($values.Count * 0.95)]
    Write-Host "$key p50=$p50 p95=$p95"
}
Write-Host "PASS $($frames.Count) animation frames, dormant settled"
