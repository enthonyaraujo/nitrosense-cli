# Shared by both launchers. No elevation, service changes or writes at sign-in.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$option = $env:NITROSENSE_DEVICE_OPTION
$action = $env:NITROSENSE_DEVICE_ACTION

function Get-AcerInterface([string]$class) {
    $devices = @(Get-WmiObject -Namespace 'root\WMI' -Class $class -ErrorAction Stop)
    if ($devices.Count -ne 1) { throw "Expected one Acer $class interface, found $($devices.Count)." }
    return $devices[0]
}

function Assert-Reply($reply) {
    if ($null -eq $reply) { throw 'Acer firmware returned no data.' }
    if ($null -ne $reply.ReturnValue -and $reply.ReturnValue -ne 0) {
        throw "Acer firmware returned status $($reply.ReturnValue)."
    }
}

function Read-BatteryLimit($device) {
    # Function 1 only. Function mask 2 would control calibration.
    $reply = $device.GetBatteryHealthControlStatus([byte]1,[byte]1,[byte[]]@(0,0))
    Assert-Reply $reply
    if ($null -eq $reply.uReturn -or @($reply.uReturn).Count -lt 1 -or
        @($reply.uReturn)[0] -ne 0 -or !([int]$reply.uFunctionList -band 1)) {
        throw 'Battery charge limit is unavailable on this firmware.'
    }
    $states = @($reply.uFunctionStatus)
    if (!$states.Count -or $null -eq $states[0] -or $states[0] -notin 0,1) {
        throw 'Unknown battery charging mode. No further changes made.'
    }
    $locked = (([int]$reply.uFunctionList -band 2) -ne 0 -and
        ($states.Count -lt 2 -or $null -eq $states[1] -or $states[1] -ne 0))
    return [pscustomobject]@{enabled=($states[0] -eq 1); locked=$locked}
}

function Read-UsbCharging($device) {
    # APGeAction function 4 reports the switch in byte 1 and cutoff in byte 2.
    $reply = $device.GetFunction([uint32]4)
    Assert-Reply $reply
    if ($null -eq $reply.uiOutput) { throw 'No power-off USB state from firmware.' }
    $raw = [uint64]$reply.uiOutput
    $state = ($raw -shr 8) -band 255
    $floor = [int](($raw -shr 16) -band 255)
    if ($state -notin 15,31) {
        throw ('Unsupported USB charging state (0x{0:X}).' -f $raw)
    }
    if ($floor -notin 10,20,30) { $floor = $null }
    return [pscustomobject]@{enabled=($state -eq 15); floor=$floor}
}

function Read-DeviceOption($device, $key) {
    if ($key -eq 'battery-limit') { return Read-BatteryLimit $device }
    return Read-UsbCharging $device
}

function Invoke-DeviceOption($key, $op) {
    if ($key -notin 'battery-limit','usb-charging' -or $op -notin 'on','off','status') {
        throw 'Invalid device option or action.'
    }
    $class = if ($key -eq 'battery-limit') { 'BatteryControl' } else { 'APGeAction' }
    $device = Get-AcerInterface $class
    $before = Read-DeviceOption $device $key
    $current = $before
    $wanted = $op -eq 'on'
    $change = $op -ne 'status' -and $before.enabled -ne $wanted
    if ($change) {
        if ($key -eq 'battery-limit') {
            if ($before.locked) { throw 'Battery calibration is active or unknown. Limit unchanged.' }
            $reply = $device.SetBatteryHealthControl([byte]1,[byte]1,[byte]$wanted,[byte[]]@(0,0,0,0,0))
            Assert-Reply $reply
            if ($null -eq $reply.uReturn -or @($reply.uReturn).Count -lt 1 -or @($reply.uReturn)[0] -ne 0) {
                throw 'Acer rejected the battery charge limit change.'
            }
        } else {
            if ($null -eq $before.floor) { throw 'Unknown USB cutoff. Cannot safely preserve the existing threshold.' }
            $switch = if ($wanted) { 15 } else { 31 }
            $word = [uint64](4 -bor ($switch -shl 8) -bor ($before.floor -shl 16))
            $reply = $device.SetFunction($word)
            Assert-Reply $reply
        }
        foreach ($ms in 500,2500) {
            Start-Sleep -Milliseconds $ms
            $current = Read-DeviceOption $device $key
            if ($current.enabled -ne $wanted) { throw "Change not confirmed by firmware. Check nitrosense $key." }
            if ($key -eq 'usb-charging' -and $current.floor -ne $before.floor) {
                throw 'USB switch changed but the cutoff differs. Check nitrosense usb-charging.'
            }
        }
    }
    $result = [ordered]@{setting=$key; enabled=$current.enabled; changed=$change}
    if ($key -eq 'battery-limit') {
        $result.limitPercent = if ($current.enabled) { 80 } else { 100 }
    } else { $result.cutoffPercent = $current.floor }
    return $result
}

function Get-DeviceError($failure) {
    $message = $failure.Exception.Message
    if ($message -match '80041003|acesso negado|access denied|access is denied' -or $failure.CategoryInfo.Category -eq 'PermissionDenied') {
        $message = 'WMI access denied. Retry in an administrator PowerShell under the same account.'
    }
    return $message
}

try {
    $model = (Get-ItemProperty -LiteralPath 'HKLM:\HARDWARE\DESCRIPTION\System\BIOS' -Name SystemProductName).SystemProductName
    if ($model -ne 'Nitro ANV15-51') { throw 'This build requires a Nitro ANV15-51.' }
    if ($option -eq 'settings' -and $action -eq 'status') {
        # Share one PowerShell startup, but keep failures independent.
        $rows = @{}
        foreach ($name in 'battery-limit','usb-charging') {
            try { $rows[$name] = Invoke-DeviceOption $name 'status' }
            catch { $rows[$name] = @{setting=$name; error=(Get-DeviceError $_)} }
        }
        $rows | ConvertTo-Json -Compress -Depth 4
    } else {
        Invoke-DeviceOption $option $action | ConvertTo-Json -Compress
    }
} catch {
    [pscustomobject]@{error=(Get-DeviceError $_)} | ConvertTo-Json -Compress
}
