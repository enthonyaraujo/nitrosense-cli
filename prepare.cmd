@echo off
setlocal
cd /d "%~dp0"
set "RUSTUP_HOME=%CD%\.tools\rustup"
set "CARGO_HOME=%CD%\.tools\cargo"
set "PATH=%CARGO_HOME%\bin;%PATH%"
set "HOST=x86_64-pc-windows-gnu"
if exist "%CARGO_HOME%\bin\rustup.exe" goto toolchain
if not exist .tools mkdir .tools
echo Downloading the official Rust installer for Windows x64...
set "URL=https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe"
curl.exe --fail --show-error --location --proto "=https" "%URL%" -o .tools\rustup-init.exe || exit /b 1
curl.exe --fail --show-error --location --proto "=https" "%URL%.sha256" -o .tools\rustup.sha256 || exit /b 1
powershell.exe -NoProfile -NonInteractive -Command "if ((Get-FileHash -Algorithm SHA256 .tools\rustup-init.exe).Hash -ne ((Get-Content .tools\rustup.sha256 -Raw).Trim() -split '\s+')[0]) {throw 'Rust installer checksum mismatch'}" || exit /b 1
.tools\rustup-init.exe -y --no-modify-path --default-host %HOST% --default-toolchain stable --profile minimal || exit /b 1
:toolchain
if not exist "%RUSTUP_HOME%\toolchains\stable-%HOST%\bin\rustc.exe" rustup.exe toolchain install stable-%HOST% --profile minimal
set "RUSTUP_TOOLCHAIN=stable-%HOST%"
cargo.exe --version || exit /b 1
cargo.exe fetch --target %HOST% || exit /b 1
echo Rust is ready.
