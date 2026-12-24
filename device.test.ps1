# No live WMI calls. A fixture implements the four methods on two fake interfaces.
$ErrorActionPreference = 'Stop'
$script:deviceScript = [scriptblock]::Create((Get-Content .\src\device.ps1 -Raw))
$oldOption = $env:NITROSENSE_DEVICE_OPTION
$oldAction = $env:NITROSENSE_DEVICE_ACTION
function Get-ItemProperty { [pscustomobject]@{SystemProductName='Nitro ANV15-51'} }
function Start-Sleep { param($Milliseconds) $script:delays += $Milliseconds }
function Get-WmiObject {
    param($Namespace, $Class)
    if ($Namespace -ne 'root\WMI') { throw 'Unexpected namespace' }
    if ($Class -eq 'BatteryControl') { return $script:battery }
    if ($Class -eq 'APGeAction') { return $script:usb }
    throw 'Unexpected WMI class'
}
function Invoke-Fixture($key, $op) {
    $env:NITROSENSE_DEVICE_OPTION = $key
    $env:NITROSENSE_DEVICE_ACTION = $op
    $script:delays = @()
    $r = & $script:deviceScript
    return ($r | ConvertFrom-Json)
}
function Assert-Case($condition, $name) {
    if (!$condition) { throw "Failed: $name" }
    Write-Output "Passed: $name"
}
$script:battery = [pscustomobject]@{state=1;calibration=0;features=3;writes=0;fail=$false}
$battery | Add-Member ScriptMethod GetBatteryHealthControlStatus {
    param($num,$query,$reserved)
    if ($num -ne 1 -or $query -ne 1 -or $reserved.Count -ne 2) { throw 'Read arguments' }
    [pscustomobject]@{uFunctionStatus=[byte[]]@($this.state,$this.calibration);uReturn=[byte[]]@(0,0);uFunctionList=$this.features}
}
$battery | Add-Member ScriptMethod SetBatteryHealthControl {
    param($num,$mask,$status,$reserved)
    if ($num -ne 1 -or $mask -ne 1 -or $reserved.Count -ne 5 -or ($reserved -join '') -ne '00000') { throw 'Write arguments' }
    $this.writes++
    if ($this.fail) { return [pscustomobject]@{uReturn=1} }
    $this.state=$status
    [pscustomobject]@{uReturn=0}
}
$script:usb = [pscustomobject]@{word=0x1e1f00;writes=0;revert=$false;reads=0}
$usb | Add-Member ScriptMethod GetFunction {
    param($query)
    if ($query -ne 4) { throw 'Invalid APGeAction query' }
    if ($this.revert -and $this.reads -eq 2) { $this.word=0x1e1f00 }
    $this.reads++
    [pscustomobject]@{uiOutput=[uint64]$this.word;ReturnValue=0}
}
$usb | Add-Member ScriptMethod SetFunction {
    param($payload)
    if (($payload -band 255) -ne 4) { throw 'Invalid APGeAction payload' }
    $this.writes++
    $this.word = $payload -band 0xffff00
    [pscustomobject]@{ReturnValue=0}
}
try {
    $r=Invoke-Fixture settings status
    Assert-Case ($r.'battery-limit'.enabled -and !$r.'usb-charging'.enabled -and $r.'usb-charging'.cutoffPercent -eq 30) 'read both WMI settings'
    $battery.features=2
    $r=Invoke-Fixture settings status
    Assert-Case ($r.'battery-limit'.error -and $r.'usb-charging'.cutoffPercent -eq 30) 'independent batch errors'
    $battery.features=3
    $r=Invoke-Fixture settings on
    Assert-Case ($r.error -and !$battery.writes -and !$usb.writes) 'batch writes rejected'
    $r=Invoke-Fixture battery-limit status
    Assert-Case ($r.enabled -and $r.limitPercent -eq 80 -and $battery.writes -eq 0) 'read 80 percent'
    $r=Invoke-Fixture battery-limit on
    Assert-Case (!$r.changed -and $battery.writes -eq 0) 'skip redundant write'
    $r=Invoke-Fixture battery-limit off
    Assert-Case ($r.changed -and !$r.enabled -and $r.limitPercent -eq 100 -and ($delays -join ',') -eq '500,2500') 'allow full charge and verify twice'
    $r=Invoke-Fixture battery-limit on
    Assert-Case ($r.changed -and $battery.state -eq 1 -and $battery.writes -eq 2) 'set only the 80 percent flag'
    $battery.calibration=1
    $r=Invoke-Fixture battery-limit off
    Assert-Case ($r.error -match 'calibration' -and $battery.writes -eq 2) 'block changes during calibration'
    $battery.calibration=0
    $battery.features=2
    $r=Invoke-Fixture battery-limit off
    Assert-Case ($r.error -and $battery.writes -eq 2) 'unsupported limit'
    $battery.features=3
    $battery.fail=$true
    $r=Invoke-Fixture battery-limit off
    Assert-Case ($r.error -match 'rejected' -and $battery.writes -eq 3) 'firmware refusal'
    $r=Invoke-Fixture usb-charging status
    Assert-Case (!$r.enabled -and $r.cutoffPercent -eq 30 -and !$usb.writes) 'read USB state'
    foreach ($floor in 10,20,30) {
        $usb.word=($floor -shl 16) -bor 0x1f00
        $r=Invoke-Fixture usb-charging on
        Assert-Case ($r.changed -and $r.enabled -and $usb.word -eq (($floor -shl 16) -bor 0x0f00)) "USB on preserves $floor percent"
        $r=Invoke-Fixture usb-charging off
        Assert-Case ($r.changed -and !$r.enabled -and $r.cutoffPercent -eq $floor) "USB off preserves $floor percent"
    }
    $usb.word=0x1f00
    $r=Invoke-Fixture usb-charging on
    Assert-Case ($r.error -and $usb.writes -eq 6) 'unknown cutoff blocks write'
    $usb.word=0
    $r=Invoke-Fixture usb-charging on
    Assert-Case ($r.error -and $usb.writes -eq 6) 'unknown USB state blocks write'
    $usb.word=0x1e1f00
    $usb.reads=0
    $usb.revert=$true
    $r=Invoke-Fixture usb-charging on
    Assert-Case ($r.error -match 'not confirmed' -and $usb.writes -eq 7) 'late reversion detected without retry'
    $r=Invoke-Fixture usb-charging toggle
    Assert-Case ($r.error -match 'Invalid' -and $usb.writes -eq 7) 'invalid input rejected'
} finally {
    $env:NITROSENSE_DEVICE_OPTION=$oldOption
    $env:NITROSENSE_DEVICE_ACTION=$oldAction
}
