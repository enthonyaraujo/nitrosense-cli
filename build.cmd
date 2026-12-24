@echo off
setlocal
cd /d "%~dp0"
set "RUSTUP_HOME=%CD%\.tools\rustup"
set "CARGO_HOME=%CD%\.tools\cargo"
set "RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu"
set "PATH=%CARGO_HOME%\bin;%PATH%"
if not exist "%CARGO_HOME%\bin\cargo.exe" goto prepare
if exist Cargo.lock goto build
:prepare
call "%~dp0prepare.cmd" || exit /b 1
:build
cargo.exe test --offline --locked || exit /b 1
cargo.exe build --release --offline --locked || exit /b 1
target\release\nitrosense.exe --version || exit /b 1
target\release\nitrosense.exe --help >nul || exit /b 1
echo Release ready in target\release\nitrosense.exe
