@echo off
setlocal
node "%~dp0cli.cjs" %*
exit /b %errorlevel%
