# Windows PowerShell 5.1. Inventory only. Never invoke vendor WMI methods.
$ErrorActionPreference = 'Stop'
if ([Console]::IsOutputRedirected) { [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false) }
$bios = Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\BIOS'
$issues = [Collections.Generic.List[string]]::new()
function Add-InventoryIssue([string]$area, $failure) {
    # Do not include exception messages containing the computer name.
    $issues.Add(('{0} {1} (0x{2:X8})' -f $area, $failure.Exception.StatusCode, $failure.Exception.HResult))
}

$system = $null
try {
    $system = Get-CimInstance Win32_ComputerSystem -Property Manufacturer, Model, SystemFamily -OperationTimeoutSec 5
} catch { Add-InventoryIssue 'Win32_ComputerSystem' $_ }

$display = @(
    try {
        foreach ($gpu in Get-CimInstance Win32_VideoController -Property PNPDeviceID -OperationTimeoutSec 5) {
            if ($gpu.PNPDeviceID -match '^PCI\\VEN_[0-9A-F]{4}&DEV_[0-9A-F]{4}&SUBSYS_[0-9A-F]{8}') {
                $Matches[0]
            }
        }
    } catch { Add-InventoryIssue 'Win32_VideoController' $_ }
)
$agentIds = @(
    try {
        $key = 'HKLM:\SYSTEM\CurrentControlSet\Enum\ACPI\1025165F'
        if (Test-Path -LiteralPath $key) {
            foreach ($node in Get-ChildItem -LiteralPath $key) {
                (Get-ItemProperty -LiteralPath $node.PSPath).HardwareID |
                    Where-Object { $_ -match '^ACPI\\VEN_1025&DEV_165F&SUBSYS_[0-9A-F]{8}$' }
            }
        }
    } catch { Add-InventoryIssue 'ACPI 1025165F' $_ }
)

$interfaces = foreach ($name in 'AcerGamingFunction', 'APGeAction', 'BatteryControl') {
    $entry = [ordered]@{ class = $name; methods = $null; instances = $null }
    try {
        $schema = Get-CimClass -Namespace root/WMI -ClassName $name -OperationTimeoutSec 5
        $entry.methods = @(foreach ($method in $schema.CimClassMethods) {
            $params = foreach ($param in $method.Parameters) {
                '{0} {1}' -f $param.CimType, $param.Name
            }
            '{0}({1})' -f $method.Name, ($params -join ', ')
        })
        $entry.instances = @(foreach ($device in Get-CimInstance -Namespace root/WMI -ClassName $name -Property InstanceName -OperationTimeoutSec 5) {
            if ($device.InstanceName -match '^ACPI\\PNP0C14\\APGe_\d+$') {
                $device.InstanceName
            } else {
                'other'
            }
        })
    } catch { Add-InventoryIssue $name $_ }
    $entry
}

[ordered]@{
    manufacturer = $system.Manufacturer
    model = $system.Model
    family = $system.SystemFamily
    systemProductName = $bios.SystemProductName
    board = $bios.BaseBoardProduct
    bios = $bios.BIOSVersion
    agentHardwareIds = @($agentIds | Sort-Object -Unique)
    displayHardwareIds = $display
    interfaces = @($interfaces)
    issues = $issues.ToArray()
} | ConvertTo-Json -Depth 6
