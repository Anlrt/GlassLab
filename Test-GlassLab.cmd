@echo off
setlocal EnableExtensions DisableDelayedExpansion
pushd "%~dp0" || exit /b 1
if not exist ".\GlassLab.exe" (
  echo Run this file from the extracted Glass Lab build folder.
  popd
  exit /b 1
)
set "out=GlassLab-results-%RANDOM%-%RANDOM%"
mkdir "%out%" || exit /b 1
set "failed=0"
set "display=1"
if /i "%~1"=="--offscreen" set "display=0"
echo Glass Lab local tests. Results stay in %out%.
if "%display%"=="1" echo Two fullscreen sessions will run for about 48 seconds each. Esc ends the current session.
call :test dx12
call :test vulkan
echo.
echo Results saved in %out%.
if "%failed%"=="1" echo Some tests could not run. See status.txt in the results folder.
if "%display%"=="1" pause
popd
exit /b %failed%

:test
set "WGPU_BACKEND=%~1"
echo.
echo Testing %~1
call :run bench "%out%\%~1-bench"
if not "%result%"=="0" exit /b 1
call :run stress "%out%\%~1-stress"
if exist ".\GlassControlStress.exe" call :controls "%out%\%~1-controls.csv"
call :run smoke-recovery
if "%display%"=="1" call :run display-test "%out%\%~1-frames.csv"
exit /b 0

:controls
echo   controls
".\GlassControlStress.exe" >"%~1"
set "result=%errorlevel%"
>>"%out%\status.txt" echo %WGPU_BACKEND% controls exit=%result%
if not "%result%"=="0" set "failed=1"
exit /b %result%

:run
echo   %~1
".\GlassLab.exe" --%~1 %2
set "result=%errorlevel%"
>>"%out%\status.txt" echo %WGPU_BACKEND% %~1 exit=%result%
if not "%result%"=="0" set "failed=1"
exit /b %result%
