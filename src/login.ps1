# Per-user Windows Startup shortcut. Use absolute paths to avoid the Acer GUI alias.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$operation = $env:NITROSENSE_LOGIN_ACTION
if ($operation -notin 'enable','disable','status') { throw 'Invalid operation.' }
$folder = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Startup'
$file = Join-Path $folder 'NitroSense CLI - Restore.lnk'
$label = 'NitroSense CLI - restore saved mode and fans at sign-in'
$target = $env:NITROSENSE_LOGIN_EXE
$arguments = 'persist apply'
if ($env:NITROSENSE_LOGIN_JS) {
    $arguments = '"' + $env:NITROSENSE_LOGIN_JS + '" ' + $arguments
}
$shell = New-Object -ComObject WScript.Shell
if (Test-Path -LiteralPath $file) {
    $old = $shell.CreateShortcut($file)
    if ($old.Description -ne $label -or $old.Arguments -notmatch '(^| )persist apply$') {
        throw 'An unrelated shortcut uses the same name. No changes made.'
    }
}
if ($operation -eq 'enable') {
    if (!(Test-Path -LiteralPath $target -PathType Leaf)) { throw 'CLI executable not found.' }
    if ($env:NITROSENSE_LOGIN_JS -and !(Test-Path -LiteralPath $env:NITROSENSE_LOGIN_JS -PathType Leaf)) {
        throw 'CLI script not found.'
    }
    if (!$old -or $old.TargetPath -ne $target -or $old.Arguments -ne $arguments) {
        $link = $shell.CreateShortcut($file)
        $link.TargetPath = $target
        $link.WorkingDirectory = Split-Path -Parent $target
        $link.Arguments = $arguments
        $link.Description = $label
        $link.WindowStyle = 7
        $link.Save()
    }
} elseif ($operation -eq 'disable' -and $old) {
    Remove-Item -LiteralPath $file -ErrorAction Stop
}
$present = Test-Path -LiteralPath $file -PathType Leaf
if ($present) {
    $link = $shell.CreateShortcut($file)
    if (!(Test-Path -LiteralPath $link.TargetPath -PathType Leaf)) { throw 'Shortcut target missing. Run persist enable.' }
    if ($operation -eq 'enable' -and ($link.TargetPath -ne $target -or $link.Arguments -ne $arguments)) {
        throw 'Shortcut verification failed.'
    }
}
if ($operation -ne 'status' -and $present -ne ($operation -eq 'enable')) { throw 'Shortcut verification failed.' }
[pscustomobject]@{enabled=$present; shortcut=$file} | ConvertTo-Json -Compress
