# Read-only by default. The foreground test opts into named timer actions.
# Return only fixture names and island controls. Never record personal titles.
param([Parameter(Mandatory=$true)][int]$ProcessId, [Parameter(Mandatory=$true)][long]$Handle,
      [switch]$Live, [switch]$FocusActions)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$element = [System.Windows.Automation.AutomationElement]
$scope = [System.Windows.Automation.TreeScope]
$condition = [System.Windows.Automation.Condition]::TrueCondition
while (($request = [Console]::ReadLine()) -ne $null) {
    if ($request -eq 'stop') { break }
    try {
        $root = $element::FromHandle([IntPtr]$Handle)
        if ($root.Current.ProcessId -ne $ProcessId) { throw 'Wrong process' }
        $track = $time = ''
        if (!$Live) {
            $title = $root.Current.Name
            $track = [regex]::Match($title, 'Desktop [AB]|Browser Test|Unknown title|Focus complete').Value
            $time = [regex]::Match($title, '\b[0-9]{2}:[0-9]{2}\b').Value
        } elseif ($request -eq 'combined') {
            # The compact MusicAndFocus panel puts the timer before the title.
            $time = [regex]::Match($root.Current.Name, '^INV Island, (?:Focus paused, )?((?:[01][0-9]|2[0-5]):[0-5][0-9]), ').Groups[1].Value
        } elseif ($request -eq 'timer') {
            # Focus and expanded panels end with the labeled countdown.
            $time = [regex]::Match($root.Current.Name, ', (?:Focus|Paused), ((?:[01][0-9]|2[0-5]):[0-5][0-9])$').Groups[1].Value
        }
        $children = $root.FindAll($scope::Children, $condition)
        if ($Live -and $FocusActions -and $request -in @('start5', 'done', 'cancel-test')) {
            $name = switch ($request) {
                'start5' { 'Start 5 minute focus timer' }
                'done' { 'Dismiss focus completion' }
                'cancel-test' { 'Cancel focus timer' }
            }
            $action = [System.Windows.Automation.InvokePattern]
            $invoked = $false
            foreach ($child in $children) {
                $item = $child.Current
                if ($item.ProcessId -eq $ProcessId -and $item.IsEnabled -and $item.Name -ceq $name -and
                    $item.ControlType -eq [System.Windows.Automation.ControlType]::Button) {
                    $child.GetCurrentPattern($action::Pattern).Invoke()
                    $invoked = $true
                    break
                }
            }
            [Console]::WriteLine((@{invoked=$invoked} | ConvertTo-Json -Compress))
            continue
        }
        $buttons = @()
        foreach ($child in $children) {
            $item = $child.Current
            if ($item.ControlType -eq [System.Windows.Automation.ControlType]::Button) {
                $buttons += @{ name=$item.Name; enabled=$item.IsEnabled; focus=$item.HasKeyboardFocus }
            }
        }
        $result = @{ track=$track; time=$time; buttons=$buttons }
        [Console]::WriteLine(($result | ConvertTo-Json -Compress -Depth 4))
    } catch { [Console]::WriteLine('{}') }
}
