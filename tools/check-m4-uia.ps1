# Run with Windows PowerShell on an interactive desktop after cargo build --release.
# Only invokes controls that belong to this test's island and focus timer.
param(
    [string]$Executable,
    [ValidateRange(1,100)][int]$Cycles = 1,
    [switch]$PrivateDesktop,
    [switch]$Cards,
    [ValidateSet('Monochrome','Obsidian')][string]$Skin = 'Monochrome'
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class IslandProbe {
    [DllImport("user32.dll")] public static extern IntPtr FindWindowW([MarshalAs(UnmanagedType.LPWStr)] string cls, IntPtr name);
    [DllImport("user32.dll")] public static extern int GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32.dll")] public static extern int PostMessageW(IntPtr h, int msg, int wp, int lp);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
}
'@
[void][IslandProbe]::SetProcessDpiAwarenessContext(-4)
if ([IslandProbe]::FindWindowW('InvIsland', [IntPtr]::Zero) -ne 0) {
    throw 'Close the existing island first.'
}
$target = Join-Path (Split-Path -Parent $PSScriptRoot) 'target'
if (!$Executable) { $Executable = Join-Path $target 'release\inv-island.exe' }
$start = [System.Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $Executable).Path)
$start.UseShellExecute = $false
if ($PrivateDesktop) {
    if (!$env:INV_M5_DESKTOP) { throw 'Launch through private-m5.py' }
    $start.Arguments = '--test-desktop'
}
if ($Cards) {
    if (!$PrivateDesktop) { throw 'Use the private desktop for the cards test.' }
    $start.Arguments += ' --cards'
}
$local = Join-Path $target ('m4-uia-' + [guid]::NewGuid())
$folder = Join-Path $local 'INVIsland\skins'
[void][System.IO.Directory]::CreateDirectory($folder)
[System.IO.File]::WriteAllText((Join-Path $folder 'active.txt'), $Skin)
Write-Host "Testing $Skin"
$start.EnvironmentVariables['LOCALAPPDATA'] = $local
$app = [System.Diagnostics.Process]::Start($start)
$window = [IntPtr]::Zero
function Test-IslandWindow {
    $owner = 0
    [void][IslandProbe]::GetWindowThreadProcessId($window, [ref]$owner)
    return $owner -eq $app.Id
}
try {
    for ($i = 0; $i -lt 80; $i++) {
        $window = [IslandProbe]::FindWindowW('InvIsland', [IntPtr]::Zero)
        if ((Test-IslandWindow) -and [IslandProbe]::IsWindowVisible($window)) { break }
        Start-Sleep -Milliseconds 50
    }
    if (!(Test-IslandWindow) -or ![IslandProbe]::IsWindowVisible($window)) {
        throw 'Test window unavailable. Check for full-screen suppression.'
    }
    Start-Sleep -Milliseconds 500
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($window)
    if ($root.Current.ProcessId -ne $app.Id) { throw 'Unexpected provider process' }
    # Batch property retrieval. A button can be retired between separate
    # Current queries when playback changes or an Invoke swaps a toggle.
    $cache = [System.Windows.Automation.CacheRequest]::new()
    $type = [System.Windows.Automation.AutomationElement]
    foreach ($property in @($type::ControlTypeProperty,$type::NameProperty,
        $type::BoundingRectangleProperty,$type::IsEnabledProperty,$type::IsKeyboardFocusableProperty)) {
        $cache.Add($property)
    }
    function Read-Panel {
        $scope = $cache.Activate()
        try {
            $root.FindAll([System.Windows.Automation.TreeScope]::Children,
                [System.Windows.Automation.Condition]::TrueCondition)
        } finally { $scope.Dispose() }
    }
    function Invoke-BodyClick {
        if (!(Test-IslandWindow)) { throw 'Wrong island window' }
        $point = 15 * 65537
        [void][IslandProbe]::PostMessageW($window, 513, 1, $point)
        [void][IslandProbe]::PostMessageW($window, 514, 0, $point)
    }
    function Wait-RetiredButton($Button) {
        # Invoke posts to the UI thread. Do not walk the old toggle's
        # siblings while the provider is replacing its action and runtime ID.
        $limit = [Diagnostics.Stopwatch]::StartNew()
        do {
            try {
                [void]$Button.GetCurrentPropertyValue($type::NameProperty)
            } catch {
                if ($_.Exception.GetBaseException() -is [System.Windows.Automation.ElementNotAvailableException]) {
                    return
                }
                throw
            }
            Start-Sleep -Milliseconds 10
        } while ($limit.ElapsedMilliseconds -lt 1200)
        throw "Previous action remained available after Invoke"
    }
    function Invoke-PanelButton($Button) {
        $Button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    }
    function Invoke-LocalClick($Button) {
        if (!(Test-IslandWindow)) { throw 'Wrong island window' }
        $bounds = $Button.Cached.BoundingRectangle
        $shell = $root.Current.BoundingRectangle
        $x = [int]($bounds.Left + $bounds.Width / 2 - $shell.Left)
        $y = [int]($bounds.Top + $bounds.Height / 2 - $shell.Top)
        $point = ($y -shl 16) -bor $x
        [void][IslandProbe]::PostMessageW($window, 513, 1, $point)
        [void][IslandProbe]::PostMessageW($window, 514, 0, $point)
    }
    function Wait-PanelAction([string]$Expected) {
        $limit = [Diagnostics.Stopwatch]::StartNew()
        do {
            $buttons = @(Read-Panel)
            # Read the shell last. During expansion it can grow between
            # queries, but it must already contain every sampled control.
            $shell = $root.Current.BoundingRectangle
            $found = $null
            $stale = $false
            foreach ($button in $buttons) {
                if ($null -eq $button) {throw "null element returned for $Expected"}
                $info = $button.Cached
                if ($null -eq $info.ControlType -and !$info.Name -and
                    ($null -eq $info.BoundingRectangle -or $info.BoundingRectangle.IsEmpty)) {
                    $stale = $true
                    break
                }
                if ($info.ControlType -ne [System.Windows.Automation.ControlType]::Button -or
                    !$info.Name -or $info.BoundingRectangle.IsEmpty -or
                    $info.BoundingRectangle.Width -le 0 -or $info.BoundingRectangle.Height -le 0 -or
                    !$shell.Contains($info.BoundingRectangle) -or
                    ($info.IsEnabled -ne $info.IsKeyboardFocusable)) {
                    throw ("Waiting for {0}, got role={1} name={2} bounds={3} enabled={4} focusable={5} count={6}" -f
                        $Expected,$info.ControlType.ProgrammaticName,$info.Name,$info.BoundingRectangle,
                        $info.IsEnabled,$info.IsKeyboardFocusable,$buttons.Count)
                }
                if ($info.Name -eq $Expected -and $info.IsEnabled) { $found = $button }
            }
            if (!$stale -and $found) { return $found }
            Start-Sleep -Milliseconds 15
        } while ($limit.ElapsedMilliseconds -lt 1200)
        throw "Missing $Expected after 1.2 s"
    }
    $steps = @('Start 25 minute focus timer', 'Pause focus timer', 'Resume focus timer',
        'Cancel focus timer', 'Start 25 minute focus timer')
    for ($cycle = 1; $cycle -le $Cycles; $cycle++) {
        if ($PrivateDesktop) {
            # No cursor is available here. A stale WM_MOUSEMOVE must never
            # expand the window once the 250 ms hover delay has elapsed.
            [void][IslandProbe]::PostMessageW($window,512,0,15 * 65537)
            Start-Sleep -Milliseconds 490
            $compact = @(Read-Panel)
            if ($compact.Count -gt 1 -or ($compact.Count -eq 1 -and $compact[0].Cached.Name -like '*timer*')) {
                throw "Stale mouse move opened panel in cycle $cycle"
            }
        }
        Invoke-BodyClick
        if ($Cards) {
            Start-Sleep -Milliseconds 250
            $controls = Wait-PanelAction 'Show Controls card'
            $timer = Wait-PanelAction $steps[0]
            Invoke-LocalClick $controls
            Wait-RetiredButton $timer
            # Inspect the Windows launch actions without opening Settings.
            $mixer = Wait-PanelAction 'Open Windows Volume Mixer'
            [void](Wait-PanelAction 'Open Windows Bluetooth settings')
            Invoke-PanelButton (Wait-PanelAction 'Show File Shelf card')
            Wait-RetiredButton $mixer
            $paste = Wait-PanelAction 'Paste one local file from Explorer'
            Invoke-PanelButton (Wait-PanelAction 'Show Quick Note card')
            Wait-RetiredButton $paste
            $edit = Wait-PanelAction 'Edit quick note'
            [void](Wait-PanelAction 'Paste clipboard into note')
            # Send synthetic characters to this test HWND only. Never open the
            # system clipboard, which is shared with the input desktop.
            Start-Sleep -Milliseconds 230
            Invoke-LocalClick $edit
            for ($j=0; $j -lt 60 -and $root.Current.Name -notlike '*Esc to finish*'; $j++) {
                Start-Sleep -Milliseconds 20
            }
            if ($root.Current.Name -notlike '*Esc to finish*') {
                $active = (Read-Panel | ForEach-Object {$_.Cached.Name}) -join ', '
                $focusFailed = $root.Current.Name -like '*Try tray*'
                throw "Note did not enter editing mode. Focus declined $focusFailed. Available controls $active"
            }
            foreach ($ch in 'Test note'.ToCharArray()) {
                [void][IslandProbe]::PostMessageW($window,258,[int]$ch,1)
            }
            # Wait for the last WM_CHAR before caching the button tree. Copy
            # and Clear change identity when the first character arrives.
            for ($j=0; $j -lt 60 -and $root.Current.Name -notlike '*9 / 2000 B*'; $j++) {
                Start-Sleep -Milliseconds 20
            }
            if ($root.Current.Name -notlike '*9 / 2000 B*') {throw 'Note did not receive all characters'}
            $clear = Wait-PanelAction 'Clear quick note'
            if ($root.Current.Name -like '*Test note*') {throw 'Private note leaked into the window name'}
            [void][IslandProbe]::PostMessageW($window,256,27,1)
            Invoke-PanelButton $clear
            Wait-RetiredButton $clear
            Invoke-PanelButton (Wait-PanelAction 'Show Activity card')
            Wait-RetiredButton $edit
            Write-Host "Cycle $cycle passed Activity, Controls, Shelf, Notes input and clearing"
        }
        for ($i = 0; $i -lt $steps.Count; $i++) {
            $requested = Wait-PanelAction $steps[$i]
            if ($i -lt $steps.Count - 1) {
                Invoke-PanelButton $requested
                Wait-RetiredButton $requested
            }
        }
        if ($Cards -and $cycle -eq $Cycles) {
            Invoke-PanelButton (Wait-PanelAction 'Hide island for 10 minutes')
            for ($j = 0; $j -lt 60 -and [IslandProbe]::IsWindowVisible($window); $j++) {
                Start-Sleep -Milliseconds 20
            }
            if ([IslandProbe]::IsWindowVisible($window) -or $app.HasExited) {
                throw 'Quick Hide did not hide the running island.'
            }
            Write-Host "Cycle $cycle passed timer sequence and Quick Hide"
            break
        }
        Invoke-BodyClick
        if ($Skin -eq 'Obsidian') {
            Start-Sleep -Milliseconds 240
        } else {
            Start-Sleep -Milliseconds 90
        }
        if (@(Read-Panel | Where-Object { $_.Cached.Name -like '*timer*' }).Count) {
            throw "Pin did not release after cycle $cycle"
        }
        Write-Host "Cycle $cycle passed Start / Pause / Resume / Cancel / Start"
    }
    Write-Host 'UI Automation checks passed'
} finally {
    try {
        if (Test-IslandWindow) { [void][IslandProbe]::PostMessageW($window, 16, 0, 0) }
        if (!$app.WaitForExit(3000)) {
            $app.Kill()
            throw 'Test island did not exit normally'
        }
        if ($app.ExitCode -ne 0) { throw "Unexpected exit code $($app.ExitCode)" }
    } finally {
        Remove-Item -LiteralPath $local -Recurse -Force -ErrorAction SilentlyContinue
    }
}
