@echo off
setlocal EnableExtensions DisableDelayedExpansion
call "%~dp0Test-GlassLab-UI.cmd" -Panel
set "result=%errorlevel%"
pause
exit /b %result%
