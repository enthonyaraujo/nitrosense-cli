# Embedded in the Rust binary and shared with the Node launcher.
# Keep all operations restricted to known Acer GUI targets.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$operation = $env:NITROSENSE_STARTUP_ACTION
if ($operation -notin 'status','disable','restore') { throw 'Invalid startup action.' }

function Test-AcerGui([string]$path) {
    $path = $path.Trim().Trim('"')
    $path = $path -replace '^%ProgramFiles%\\', 'C:\Program Files\'
    return ($path -eq 'C:\Program Files\NitroSense\Prerequisites\NitroSenseLauncher.exe' -or
        $path -match '^C:\\Program Files\\WindowsApps\\ULICTekInc\.NitroSenseforNotebook_[0-9.]+_x64__nt9dgb7efx6bt\\app\\NitroSense\.exe$')
}

function Get-StartupIdentity($task) {
    $actions = @($task.Actions)
    if ($actions.Count -ne 1 -or !(Test-AcerGui $actions[0].Execute)) { return }
    $types = @($task.Triggers | ForEach-Object { $_.CimClass.CimClassName })
    if (!$types.Count) { return }
    foreach ($type in $types) {
        if ($type -notin 'MSFT_TaskLogonTrigger','MSFT_TaskBootTrigger') { return }
    }
    $id = @($task.TaskPath, $task.TaskName, $actions[0].Execute, $actions[0].Arguments,
        $actions[0].WorkingDirectory, $task.Principal.UserId, ($types -join ',')) | ConvertTo-Json -Compress
    $hash = [Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($hash.ComputeHash([Text.Encoding]::UTF8.GetBytes($id))).Replace('-','') }
    finally { $hash.Dispose() }
}

function Read-StartupTask($task) {
    $check = @(Get-ScheduledTask -TaskPath $task.TaskPath -TaskName $task.TaskName -ErrorAction Stop |
        Where-Object { $_.TaskName -eq $task.TaskName -and $_.TaskPath -eq $task.TaskPath })
    if ($check.Count -ne 1 -or (Get-StartupIdentity $check[0]) -ne (Get-StartupIdentity $task)) {
        throw 'The startup task changed during verification.'
    }
    return $check[0]
}

function Update-AcerTask($task, $identity) {
    $marker = Join-Path $stateDir "$identity.disabled"
    $managed = Test-Path -LiteralPath $marker -PathType Leaf
    $enabled = [bool]$task.Settings.Enabled
    $changed = $false
    if ($operation -eq 'disable' -and $enabled) {
        # A marker records only the identity, never an executable to run.
        [void][IO.Directory]::CreateDirectory($stateDir)
        $current = Read-StartupTask $task
        if (!$current.Settings.Enabled) { throw 'Task changed during inspection.' }
        if (!$managed) { [IO.File]::WriteAllText($marker, 'NitroSense CLI') }
        try {
            Disable-ScheduledTask -InputObject $current -ErrorAction Stop | Out-Null
            if ((Read-StartupTask $task).Settings.Enabled) { throw 'Disable not confirmed.' }
        }
        catch {
            if (!$managed -and (Read-StartupTask $task).Settings.Enabled) { [IO.File]::Delete($marker) }
            throw
        }
        $changed = $true
        $enabled = $false
        $managed = $true
    } elseif ($operation -eq 'restore' -and $managed) {
        if (!$enabled) {
            $current = Read-StartupTask $task
            Enable-ScheduledTask -InputObject $current -ErrorAction Stop | Out-Null
            if (!(Read-StartupTask $task).Settings.Enabled) { throw 'Restore not confirmed.' }
            $changed = $true
            $enabled = $true
        }
        [IO.File]::Delete($marker)
        $managed = $false
    }
    [pscustomobject]@{name=$task.TaskPath+$task.TaskName; enabled=$enabled; changed=$changed; managed=$managed}
}

$stateDir = Join-Path $env:LOCALAPPDATA 'NitroSense-CLI\startup'
$entries = @()
$issues = @()
$warnings = @()
try {
    $tasks = @(Get-ScheduledTask -ErrorAction Stop)
    foreach ($task in $tasks) {
        $id = Get-StartupIdentity $task
        if (!$id) {
            if (@($task.Actions | Where-Object { Test-AcerGui $_.Execute }).Count) {
                $warnings += "Skipped task with other actions or triggers: $($task.TaskPath)$($task.TaskName)"
            }
            continue
        }
        try { $entries += Update-AcerTask $task $id }
        catch { $issues += "Cannot $operation task $($task.TaskPath)$($task.TaskName). $($_.Exception.Message)" }
    }
} catch {
    $issues += 'Cannot read Windows Task Scheduler. Check access and retry in your Windows account.'
}

# Report additional startup sources without editing application commands or their arguments.
foreach ($path in 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run',
                   'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run',
                   'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run') {
    $key = Get-Item -LiteralPath $path -ErrorAction SilentlyContinue
    if (!$key) { continue }
    foreach ($name in $key.GetValueNames()) {
        $value = [string]$key.GetValue($name)
        if ($value -match '^\s*"?([^"]+?\.exe)"?(?:\s|$)' -and (Test-AcerGui $Matches[1])) {
            $warnings += "Also found a Run entry ($name). Check Settings > Apps > Startup."
        }
    }
}
if ($operation -eq 'restore' -and (Get-ChildItem -LiteralPath $stateDir -Filter '*.disabled' -ErrorAction SilentlyContinue)) {
    $issues += 'A recorded task could not be restored. Its definition or permissions may have changed.'
}
if (Get-Process -Name NitroSense -ErrorAction SilentlyContinue | Where-Object {
    $_.Path -and (Test-AcerGui $_.Path)
}) { $warnings += 'The Acer app is still running. Exit it manually to avoid profile changes.' }

$status = if ($issues.Count) { 'unverified' } elseif (!$entries.Count) { 'not found' }
          elseif (@($entries | Where-Object enabled).Count) { 'enabled' } else { 'disabled' }
$lines = @("Acer GUI startup tasks: $status")
foreach ($item in $entries) {
    $state = if ($item.enabled) { 'enabled' } else { 'disabled' }
    $lines += "  $($item.name)  [$state]"
}
if ($status -eq 'not found') { $lines += 'No dedicated boot or logon task found. Check Windows Startup apps.' }
if ($issues.Count) { $lines += 'If Windows denies access, retry the startup command as administrator.' }
$lines += $warnings + $issues
[pscustomobject]@{
    status=$status; entries=$entries; warnings=$warnings; errors=$issues; message=($lines -join [Environment]::NewLine)
} | ConvertTo-Json -Depth 5 -Compress
