@echo off
setlocal
cd /d "%~dp0"
if not "%~1"=="" if /i not "%~1"=="--keep-startup" (
  echo Usage: install.cmd [--keep-startup]
  exit /b 1
)
if not exist "C:\Program Files\nodejs\node.exe" (
  echo The Acer SDK requires Node.js in C:\Program Files\nodejs.
  exit /b 1
)
call "%~dp0build.cmd" || exit /b 1
rem This directory is already on the user's PATH on this notebook.
set "DEST=%APPDATA%\npm"
if not exist "%DEST%" mkdir "%DEST%"
if not exist "%DEST%" exit /b 1
if not exist "%DEST%\nitrosense-cli.install.json" (
  for %%F in (nitrosense.exe nitrosense.ps1 nitrosense-cli.exe nitrosense-cli.cmd nitrosense-cli.ps1) do (
    if exist "%DEST%\%%F" (
      echo Existing command detected: "%DEST%\%%F". Installation stopped.
      exit /b 1
    )
  )
)
powershell.exe -NoProfile -NonInteractive -Command "$ErrorActionPreference='Stop'; $dir=$env:DEST; $marker=Join-Path $dir 'nitrosense-cli.install.json'; $destinations=@('nitrosense.exe','nitrosense-cli.exe'); if(Test-Path -LiteralPath $marker){$last=(Get-Content -Raw -LiteralPath $marker | ConvertFrom-Json).sha256; foreach($n in $destinations){$f=Join-Path $dir $n; if((Test-Path -LiteralPath $f) -and (Get-FileHash -LiteralPath $f).Hash -ne $last){throw ('Existing file changed: '+$f)}}}; $src='target\release\nitrosense.exe'; $hash=(Get-FileHash -LiteralPath $src).Hash; foreach($n in $destinations){$f=Join-Path $dir $n; Copy-Item -LiteralPath $src -Destination $f -Force; if((Get-FileHash -LiteralPath $f).Hash -ne $hash){throw 'Copy verification failed'}}; @{sha256=$hash} | ConvertTo-Json | Set-Content -LiteralPath $marker -Encoding ASCII" || exit /b 1
"%DEST%\nitrosense.exe" --version || exit /b 1
"%DEST%\nitrosense.exe" --help >nul || exit /b 1
"%DEST%\nitrosense-cli.exe" --version || exit /b 1
echo Installed in "%DEST%".
if /i "%~1"=="--keep-startup" goto done
echo Checking Acer GUI startup tasks...
"%DEST%\nitrosense.exe" startup disable
if errorlevel 1 (
  echo CLI installed. Startup change unverified. Run nitrosense startup status.
  exit /b 1
)
echo Enabling per-user login restore...
"%DEST%\nitrosense.exe" persist enable || exit /b 1
:done
echo Run nitrosense --help or nitrosense tui.
