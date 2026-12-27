@echo off
setlocal
if /I "%~1"=="-CheckOnly" goto console
if /I "%~1"=="-ReportOnly" goto console
if not exist "%~dp0SpindleLauncher.exe" goto console
start "" "%~dp0SpindleLauncher.exe" %*
exit /b 0

:console
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0Start-Spindle.ps1" %*
set "RC=%ERRORLEVEL%"
echo.
if not "%RC%"=="0" echo Exit code: %RC%
echo Press any key to close this window...
pause >nul
exit /b %RC%
