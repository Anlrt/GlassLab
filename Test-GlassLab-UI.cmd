@echo off
setlocal EnableExtensions DisableDelayedExpansion
set "mode="
if /i "%~1"=="-Full" set "mode=-Full"
if /i "%~1"=="-Quick" set "mode=-Quick"
if /i "%~1"=="-Appearance" set "mode=-Appearance"
if /i "%~1"=="-Panel" set "mode=-Panel"
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -File "%~dp0Test-GlassLab-UI.ps1" %mode%
set "result=%errorlevel%"
if not "%result%"=="0" echo Some checks did not finish. See the messages above and status.txt if available.
if not defined mode pause
exit /b %result%
