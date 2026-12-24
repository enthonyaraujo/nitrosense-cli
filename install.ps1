[CmdletBinding()]
param([switch]$KeepStartup, [switch]$DesktopShortcut)
$ErrorActionPreference = 'Stop'
function Invoke-Checked([string]$Program, [string[]]$Options) {
    & $Program @Options
    if ($LASTEXITCODE -ne 0) { throw "$Program $Options failed ($LASTEXITCODE)" }
}
function New-NitroShortcut([string]$Desktop, [string]$Executable) {
    $file = Join-Path $Desktop 'NitroSense CLI.lnk'
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($file)
    if ((Test-Path -LiteralPath $file) -and ($link.TargetPath -ne $Executable -or $link.Arguments -ne 'tui')) {
        throw "Another shortcut already exists at $file"
    }
    $link.TargetPath = $Executable
    $link.Arguments = 'tui'
    $link.IconLocation = "$Executable,0"
    $link.WorkingDirectory = Split-Path -Parent $Executable
    $link.Description = 'NitroSense CLI dashboard'
    $link.Save()
    $saved = $shell.CreateShortcut($file)
    if ($saved.TargetPath -ne $Executable -or $saved.Arguments -ne 'tui') { throw 'Shortcut verification failed.' }
    Write-Host "Created $file"
}
Push-Location $PSScriptRoot
try {
    if (!(Test-Path 'C:\Program Files\nodejs\node.exe')) { throw 'Install Node.js in C:\Program Files\nodejs first.' }
    $cargo = (Get-Command cargo.exe -ErrorAction SilentlyContinue).Source
    if (!$cargo) {
        $cargo = "$HOME\.cargo\bin\cargo.exe"
        if (!(Test-Path $cargo)) {
            $url = 'https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe'
            $tmp = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
            try {
                $setup = Join-Path $tmp.FullName 'rustup-init.exe'
                Invoke-Checked curl.exe @('-fsSL','--proto','=https',$url,'-o',$setup)
                $digest = Invoke-Checked curl.exe @('-fsSL','--proto','=https',"$url.sha256")
                if ((Get-FileHash $setup).Hash -ne ($digest -split '\s+')[0]) { throw 'Invalid Rust installer checksum.' }
                Invoke-Checked $setup @('-y','--profile','minimal','--default-host','x86_64-pc-windows-gnu','--default-toolchain','stable')
            } finally {
                Remove-Item -LiteralPath $tmp.FullName -Recurse -Force
            }
        }
    }
    $cargoBin = Split-Path $cargo
    $env:Path = "$cargoBin;$env:Path"
    $target = Join-Path $PSScriptRoot 'target'
    Invoke-Checked $cargo @('test','--target-dir',$target)
    Invoke-Checked $cargo @('build','--release','--locked','--target-dir',$target)
    $src = Join-Path $target 'release\nitrosense.exe'
    & "$PSScriptRoot\embed-icon.ps1" -Executable $src
    Invoke-Checked $src @('--version')
    $dir = Join-Path $env:APPDATA 'npm'
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    $exe = Join-Path $dir 'nitrosense.exe'
    $marker = Join-Path $dir 'nitrosense-cli.install.json'
    $oldHash = if (Test-Path $marker) { (Get-Content $marker -Raw | ConvertFrom-Json).sha256 }
    if ((Test-Path $exe) -and (Get-FileHash $exe).Hash -ne $oldHash) { throw "Unmanaged file at $exe" }
    $hash = (Get-FileHash $src).Hash
    Copy-Item -LiteralPath $src -Destination $exe -Force
    if ((Get-FileHash $exe).Hash -ne $hash) { throw 'Copy verification failed.' }
    @{sha256=$hash} | ConvertTo-Json | Set-Content $marker -Encoding ASCII
    Invoke-Checked $exe @('--version')
    Invoke-Checked $exe @('--help') | Out-Null
    $legacy = Join-Path $dir 'nitrosense.cmd'
    if ((Test-Path $legacy) -and (Get-FileHash $legacy).Hash -eq '041361F77BFEF9C80D4FC9FA126C53D589812C12C78E791404007EF089749156') {
        Remove-Item -LiteralPath $legacy
    }
    $userPath = [Environment]::GetEnvironmentVariable('Path','User')
    if (($env:Path -split ';') -notcontains $dir -and ($userPath -split ';') -notcontains $dir) {
        $rest = ($userPath -split ';' | Where-Object { $_ -and $_ -ne $dir }) -join ';'
        [Environment]::SetEnvironmentVariable('Path',"$dir;$rest",'User')
    }
    Write-Host "Installed $exe. Open a new terminal and run nitrosense --help."
    if ($DesktopShortcut) {
        New-NitroShortcut ([Environment]::GetFolderPath('DesktopDirectory')) $exe
    }
    if (!$KeepStartup) {
        Invoke-Checked $exe @('startup','disable')
        Invoke-Checked $exe @('persist','enable')
    }
} finally {
    Pop-Location
}
