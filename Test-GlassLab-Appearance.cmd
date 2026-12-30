@echo off
setlocal EnableExtensions DisableDelayedExpansion
call "%~dp0Test-GlassLab-UI.cmd" -Appearance
set "result=%errorlevel%"
pause
exit /b %result%
