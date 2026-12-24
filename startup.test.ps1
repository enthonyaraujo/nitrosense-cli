# Run from the repository root. All scheduler calls use local fixtures.
$ErrorActionPreference = 'Stop'
$source = [scriptblock]::Create((Get-Content .\src\startup.ps1 -Raw))
$oldData = $env:LOCALAPPDATA
$oldAction = $env:NITROSENSE_STARTUP_ACTION
$env:LOCALAPPDATA = Join-Path $PWD ('.tools\startup-test-' + [guid]::NewGuid().ToString('N'))
$launcher = 'C:\Program Files\NitroSense\Prerequisites\NitroSenseLauncher.exe'
$gui = 'C:\Program Files\WindowsApps\ULICTekInc.NitroSenseforNotebook_5.2.84.0_x64__nt9dgb7efx6bt\app\NitroSense.exe'

function New-FixtureTask($name, $file, $kind='Logon', $active=$true) {
    [pscustomobject]@{
        TaskPath='\Acer\'; TaskName=$name
        Settings=[pscustomobject]@{Enabled=$active}
        Actions=@([pscustomobject]@{Execute=$file; Arguments=''; WorkingDirectory=''})
        Triggers=@([pscustomobject]@{CimClass=[pscustomobject]@{CimClassName=('MSFT_Task'+$kind+'Trigger')}})
    }
}
function Get-ScheduledTask($TaskPath, $TaskName) {
    if ($script:denyRead) { throw 'Access denied' }
    $script:fixtures | Where-Object { !$TaskName -or ($_.TaskName -eq $TaskName -and $_.TaskPath -eq $TaskPath) }
}
function Disable-ScheduledTask($InputObject) {
    if ($script:denyWrite) { throw 'Access denied' }
    $InputObject.Settings.Enabled = $false
    $script:writes++
}
function Enable-ScheduledTask($InputObject) {
    $InputObject.Settings.Enabled = $true
    $script:writes++
}
function Invoke-Fixture($op) {
    $env:NITROSENSE_STARTUP_ACTION = $op
    $raw = & $source
    $raw | ConvertFrom-Json
}
function Assert-Condition($value, $description) {
    if (!$value) { throw "Failed: $description" }
    Write-Output "Passed: $description"
}

try {
    $script:writes = 0
    $script:fixtures = @(
        New-FixtureTask 'Launcher' ('"'+$launcher+'"')
        New-FixtureTask 'Packaged' $gui 'Boot'
        New-FixtureTask 'Previous' $launcher 'Logon' $false
        New-FixtureTask 'NitroSense' 'C:\Tools\nitrosense.exe'
        New-FixtureTask 'Agent' 'C:\Windows\AcerAgentService.exe'
        New-FixtureTask 'Manual' $launcher 'Time'
        New-FixtureTask 'Mixed' $launcher
        New-FixtureTask 'Multiple' $launcher
        New-FixtureTask 'CLI' 'C:\Users\User\AppData\Roaming\npm\nitrosense.exe'
        New-FixtureTask 'Unrelated' 'C:\Unknown\NitroSenseLauncher.exe'
        New-FixtureTask 'No path' $null
    )
    $fixtures[6].Triggers += $fixtures[5].Triggers
    $fixtures[7].Actions += $fixtures[4].Actions
    $r = Invoke-Fixture 'status'
    Assert-Condition ($r.status -eq 'enabled' -and $r.entries.Count -eq 3 -and $writes -eq 0) 'read-only detection of direct Acer targets'
    $r = Invoke-Fixture 'disable'
    Assert-Condition ($r.status -eq 'disabled' -and $writes -eq 2 -and !$fixtures[0].Settings.Enabled -and !$fixtures[1].Settings.Enabled) 'dedicated boot and logon tasks disabled'
    Assert-Condition (@($fixtures[3..10] | Where-Object {!$_.Settings.Enabled}).Count -eq 0) 'services, unrelated tasks, mixed triggers and CLI left alone'
    $r = Invoke-Fixture 'disable'
    Assert-Condition ($writes -eq 2) 'reinstall is idempotent'
    $r = Invoke-Fixture 'restore'
    Assert-Condition ($r.status -eq 'enabled' -and $writes -eq 4 -and !$fixtures[2].Settings.Enabled) 'restore preserves previous user choices'
    $script:denyWrite = $true
    $r = Invoke-Fixture 'disable'
    Assert-Condition ($r.status -eq 'unverified' -and $r.errors.Count -eq 2) 'write failure reported'
    $script:denyWrite = $false
    $r = Invoke-Fixture 'disable'
    $fixtures[0].Actions[0].Arguments = '--changed'
    $r = Invoke-Fixture 'restore'
    Assert-Condition ($r.status -eq 'unverified' -and !$fixtures[0].Settings.Enabled) 'modified command not restored'
    $script:fixtures = @()
    $r = Invoke-Fixture 'status'
    Assert-Condition ($r.status -eq 'not found') 'no matches is distinct from disabled'
    $script:denyRead = $true
    $r = Invoke-Fixture 'status'
    Assert-Condition ($r.status -eq 'unverified') 'permission failure is distinct from no matches'
} finally {
    $sandbox = [IO.Path]::GetFullPath($env:LOCALAPPDATA)
    $env:LOCALAPPDATA = $oldData
    $env:NITROSENSE_STARTUP_ACTION = $oldAction
    if ((Split-Path $sandbox) -eq (Join-Path $PWD '.tools') -and (Split-Path $sandbox -Leaf) -match '^startup-test-[a-f0-9]{32}$' -and (Test-Path -LiteralPath $sandbox)) {
        Remove-Item -LiteralPath $sandbox -Recurse -Force
    }
}
