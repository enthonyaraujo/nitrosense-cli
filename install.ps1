[CmdletBinding()]
param([switch]$KeepStartup, [switch]$DesktopShortcut, [switch]$Remove,
      [switch]$Packaged, [switch]$BuildSetup, [switch]$Portuguese,
      [string]$DesktopDirectory = [Environment]::GetFolderPath('DesktopDirectory'))
$ErrorActionPreference = 'Stop'
function Get-SetupText([string]$English, [string]$Brazilian) {
    if ($Portuguese) { return $Brazilian }
    return $English
}
function Invoke-Checked([string]$Program, [string[]]$Options) {
    & $Program @Options
    if ($LASTEXITCODE -ne 0) {
        throw (Get-SetupText "$Program $Options failed ($LASTEXITCODE)" "Falha ao executar $Program $Options ($LASTEXITCODE)")
    }
}
function New-NitroShortcut([string]$Desktop, [string]$Executable) {
    $file = Join-Path $Desktop 'NitroSense CLI.lnk'
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($file)
    if ((Test-Path -LiteralPath $file) -and ($link.TargetPath -ne $Executable -or $link.Arguments -ne 'tui')) {
        throw (Get-SetupText "Another shortcut already exists at $file" "Já existe outro atalho em $file")
    }
    $link.TargetPath = $Executable
    $link.Arguments = 'tui'
    $link.IconLocation = "$Executable,0"
    $link.WorkingDirectory = Split-Path -Parent $Executable
    $link.Description = Get-SetupText 'NitroSense CLI dashboard' 'Painel do NitroSense CLI'
    $link.Save()
    $saved = $shell.CreateShortcut($file)
    if ($saved.TargetPath -ne $Executable -or $saved.Arguments -ne 'tui') {
        throw (Get-SetupText 'Shortcut verification failed.' 'Falha ao verificar o atalho.')
    }
    Write-Host (Get-SetupText "Created $file" "Atalho criado em $file")
}
function Remove-NitroShortcut([string]$File, [string]$Executable, [string]$Arguments) {
    if (!(Test-Path -LiteralPath $File -PathType Leaf)) { return }
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($File)
    if ($link.TargetPath -eq $Executable -and $link.Arguments -eq $Arguments) {
        Remove-Item -LiteralPath $File
    }
}
function Build-NitroCli {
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
    Invoke-Checked $cargo @('test','--locked','--target-dir',$target)
    Invoke-Checked $cargo @('build','--release','--locked','--target-dir',$target)
    New-Item -ItemType Directory -Path 'dist' -Force | Out-Null
    Copy-Item -LiteralPath "$target\release\nitrosense.exe" -Destination 'dist\nitrosense.exe' -Force
    & "$PSScriptRoot\embed-icon.ps1" -Executable 'dist\nitrosense.exe'
}
$restartMonitor = $false
$restoreGpu = $false
Push-Location $PSScriptRoot
try {
    if ($BuildSetup) {
        Build-NitroCli
        $compiler = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
        $output = '.\dist\NitroSense-CLI-Setup.exe'
        Invoke-Checked $compiler @('/nologo','/codepage:65001','/optimize+','/platform:x64',
            "/out:$output",'/win32icon:assets\nitrosense-cli.ico',
            '/resource:dist\nitrosense.exe,nitrosense.exe','/resource:install.ps1,install.ps1','Setup.cs')
        Invoke-Checked $output @('--verify')
        return
    }
    $dir = Join-Path $env:APPDATA 'npm'
    $exe = Join-Path $dir 'nitrosense.exe'
    $marker = Join-Path $dir 'nitrosense-cli.install.json'
    $oldHash = if (Test-Path -LiteralPath $marker) { (Get-Content -LiteralPath $marker -Raw | ConvertFrom-Json).sha256 }
    $installed = Test-Path -LiteralPath $exe -PathType Leaf
    if ($installed -and (Get-FileHash -LiteralPath $exe).Hash -ne $oldHash) {
        throw (Get-SetupText "Unmanaged file at $exe" "O instalador não reconhece o arquivo em $exe")
    }
    if ($installed) {
        $session = (Get-Process -Id $PID).SessionId
        $active = @(Get-CimInstance Win32_Process -Filter "Name='nitrosense.exe'" |
            Where-Object { $_.ExecutablePath -eq $exe })
        if ($active | Where-Object { $_.SessionId -ne $session -or $_.CommandLine -notmatch '\s--power-worker\s*$' }) {
            throw (Get-SetupText 'Close the NitroSense CLI dashboard and retry.' 'Feche o painel do NitroSense CLI e tente novamente.')
        }
        if ($active.Count) {
            if (!$Remove) {
                $before = Invoke-Checked $exe @('status','--json') | ConvertFrom-Json
                $restoreGpu = $before.mode -eq 'performance' -and $before.power -eq 'ac' -and $before.gpuOffsetMHz -eq 100 -and
                    (!$before.gpuMemoryTargetMHz -or $before.gpuMemoryOffsetMHz -eq $before.gpuMemoryTargetMHz)
            }
            Write-Host (Get-SetupText 'Stopping power monitor...' 'Parando o monitor de energia...')
            Invoke-Checked $exe @('power','stop') | Out-Null
            $restartMonitor = $true
            foreach ($worker in $active) {
                Wait-Process -Id $worker.ProcessId -Timeout 5 -ErrorAction SilentlyContinue
            }
            if (Get-Process -Name nitrosense -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) {
                throw (Get-SetupText 'CLI still in use. Retry.' 'CLI ainda em uso. Tente novamente.')
            }
        }
    }
    if ($Remove) {
        if (!$installed) { throw (Get-SetupText 'NitroSense CLI is not installed.' 'O NitroSense CLI não está instalado.') }
        $tasks = Join-Path $env:LOCALAPPDATA 'NitroSense-CLI\startup'
        if ((Test-Path -LiteralPath $tasks) -and (Get-ChildItem -LiteralPath $tasks -Filter '*.disabled')) {
            Invoke-Checked $exe @('startup','restore') | Out-Null
        }
        $login = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Startup\NitroSense CLI - Restore.lnk'
        Remove-NitroShortcut $login $exe '--login'
        Remove-NitroShortcut $login $exe 'persist apply'
        if ($DesktopDirectory) { Remove-NitroShortcut (Join-Path $DesktopDirectory 'NitroSense CLI.lnk') $exe 'tui' }
        # The npm directory and its PATH entry are shared with other commands.
        Remove-Item -LiteralPath $exe
        Remove-Item -LiteralPath $marker
        Write-Host (Get-SetupText 'NitroSense CLI has been uninstalled.' 'NitroSense CLI desinstalado.')
        return
    }
    if ($Packaged) {
        $src = Join-Path $PSScriptRoot 'nitrosense.exe'
    } else {
        Build-NitroCli
        $src = Join-Path $PSScriptRoot 'dist\nitrosense.exe'
    }
    Invoke-Checked $src @('--version')
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    $hash = (Get-FileHash $src).Hash
    Copy-Item -LiteralPath $src -Destination $exe -Force
    if ((Get-FileHash $exe).Hash -ne $hash) { throw (Get-SetupText 'Copy verification failed.' 'Falha ao verificar a cópia.') }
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
    if ($DesktopShortcut) {
        New-NitroShortcut $DesktopDirectory $exe
    }
    # Preserve the previous login choice when upgrading the managed executable.
    $login = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Startup\NitroSense CLI - Restore.lnk'
    $access = (Invoke-Checked $exe @('detect','--json') | ConvertFrom-Json).access
    $control = $access -eq 'profile'
    if (!$control) {
        Write-Host (Get-SetupText 'Login restore requires a verified profile. Run nitrosense detect.' 'Restauração no login requer perfil validado. Execute nitrosense detect.')
        if ($access -ne 'v15-basic') { $restartMonitor = $false }
    }
    if ($control -and $KeepStartup -and $installed -and (Test-Path -LiteralPath $login)) {
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut($login)
        if ($link.TargetPath -eq $exe -and $link.Arguments -eq 'persist apply') {
            Invoke-Checked $exe @('persist','enable') | Out-Null
        }
    }
    # Optional one-time import. Clean installations do not require an Acer directory.
    if (Test-Path -LiteralPath 'C:\ProgramData\OEM\NitroSense\ProfilePool\config.json') {
        & $exe profiles --json | Out-Null
        if ($LASTEXITCODE) { Write-Warning 'Could not import Acer scenarios. Run nitrosense profiles to retry.' }
    }
    if ($control -and !$KeepStartup) {
        Invoke-Checked $exe @('persist','enable') | Out-Null
    }
    if ($Packaged) {
        $prefs = Join-Path $env:LOCALAPPDATA 'NitroSense-CLI\preferences'
        [void][IO.Directory]::CreateDirectory($prefs)
        Set-Content -LiteralPath (Join-Path $prefs 'language.txt') -Encoding ASCII -Value (Get-SetupText 'en' 'pt-BR')
    }
    Write-Host (Get-SetupText "Installed NitroSense CLI at $exe" "NitroSense CLI instalado em $exe")
} finally {
    Pop-Location
    if ($restartMonitor -and (Test-Path -LiteralPath $exe)) {
        Write-Host (Get-SetupText 'Restarting power monitor...' 'Reiniciando o monitor de energia...')
        Invoke-Checked $exe @('power','start') | Out-Null
        if ($restoreGpu) {
            $current = Invoke-Checked $exe @('status','--json') | ConvertFrom-Json
            # Stopping a monitor with managed offsets also selects balanced.
            if ($current.mode -eq 'balanced' -and $current.power -eq 'ac') {
                Invoke-Checked $exe @('mode','performance','--wmi') | Out-Null
            }
        }
    }
}
