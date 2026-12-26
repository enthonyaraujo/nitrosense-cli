# Read-only diagnostic for Windows PowerShell 5.1. No Acer SDK or service IPC.
$ErrorActionPreference = 'Stop'
$bios = Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\BIOS'
if ($bios.SystemProductName -ne 'Nitro ANV15-51' -or $bios.BIOSVersion -ne 'V1.60') {
    throw 'This probe was verified only on the Nitro ANV15-51 with BIOS V1.60.'
}

function Get-FirmwareInterface([string]$name) {
    $instances = @(Get-WmiObject -Namespace root\WMI -Class $name)
    if ($instances.Count -ne 1 -or $instances[0].InstanceName -ne 'ACPI\PNP0C14\APGe_0') {
        throw "Unexpected ACPI interface for $name."
    }
    return $instances[0]
}

function Read-FirmwareWord($reply, [string]$field = 'gmOutput') {
    if ($null -eq $reply.$field -or ($null -ne $reply.ReturnValue -and $reply.ReturnValue -ne 0)) {
        throw "Missing or failed WMI response for $field."
    }
    $raw = [uint64]$reply.$field
    if ($raw -band 255) { throw ('Firmware error 0x{0:X}' -f $raw) }
    return $raw
}

$gaming = Get-FirmwareInterface AcerGamingFunction
$action = Get-FirmwareInterface APGeAction
$mode = (Read-FirmwareWord ($gaming.GetGamingMiscSetting(11))) -shr 8
$mask = (Read-FirmwareWord ($gaming.GetGamingMiscSetting(10))) -shr 8
$behavior = Read-FirmwareWord ($gaming.GetGamingFanBehavior(9))
$modes = @{0='quiet'; 1='balanced'; 4='performance'; 6='eco'}
$fans = @{1='auto'; 2='max'; 3='custom'}

function Read-Fan([int]$channel, [int]$shift, [int]$sensor) {
    $code = [int](($behavior -shr $shift) -band 3)
    $percent = (Read-FirmwareWord ($gaming.GetGamingFanSpeed($channel))) -shr 8
    $rpm = ((Read-FirmwareWord ($gaming.GetGamingSysInfo($sensor))) -shr 8) -band 65535
    if (!$fans.ContainsKey($code) -or $percent -gt 100) { throw "Unknown fan state on channel $channel." }
    return [ordered]@{behavior=$fans[$code]; storedPercent=$percent; rpm=$rpm}
}

# BK_Hotkey_Number = 132 on the tested keyboard. Keep the brightness byte separate.
$keyboard = Read-FirmwareWord ($action.GetFunction([uint32]0x88401)) uiOutput
Add-Type -AssemblyName System.Windows.Forms
$power = [Windows.Forms.SystemInformation]::PowerStatus.PowerLineStatus

$battery = Get-FirmwareInterface BatteryControl
$charge = $battery.GetBatteryHealthControlStatus([byte]1,[byte]1,[byte[]]@(0,0))
if ($charge.ReturnValue -or $charge.uReturn[0] -ne 0 -or !($charge.uFunctionList -band 1) -or
    $charge.uFunctionStatus[0] -notin 0,1) { throw 'Battery status unavailable.' }
$usb = $action.GetFunction([uint32]4)
$switch = ([uint64]$usb.uiOutput -shr 8) -band 255
if ($usb.ReturnValue -or $switch -notin 15,31) { throw 'USB status unavailable.' }

[ordered]@{
    model = $bios.SystemProductName
    bios = $bios.BIOSVersion
    power = $power.ToString()
    modeCode = $mode
    mode = $modes[[int]$mode]
    profileMask = '0x{0:X}' -f $mask
    cpu = Read-Fan 1 8 0x201
    gpu = Read-Fan 4 14 0x601
    keyboardTimeoutSeconds = ($keyboard -shr 40) -band 255
    battery = @{enabled=($charge.uFunctionStatus[0] -eq 1)}
    usb = @{enabled=($switch -eq 15); cutoffPercent=(([uint64]$usb.uiOutput -shr 16) -band 255)}
} | ConvertTo-Json -Depth 4
