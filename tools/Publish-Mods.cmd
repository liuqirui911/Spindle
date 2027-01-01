@echo off
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0build-and-publish-mods.ps1" %*
exit /b %ERRORLEVEL%
