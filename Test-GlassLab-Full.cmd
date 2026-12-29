@echo off
setlocal EnableExtensions DisableDelayedExpansion
call "%~dp0Test-GlassLab-UI.cmd" -Full
set "result=%errorlevel%"
pause
exit /b %result%
