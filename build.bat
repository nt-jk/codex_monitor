@echo off
setlocal

if not "%~2"=="" goto usage
if "%~1"=="" goto run
if /i "%~1"=="build" goto run
if /i "%~1"=="full" goto run
if /i "%~1"=="clean" goto run
if /i "%~1"=="--help" goto help

:usage
call :help
exit /b 2

:help
echo Usage: build.bat [full ^| clean ^| --help]
echo   (none)  Build release in parallel using the CPU count and Cargo.lock.
echo   full    Run cargo clean, preserve data/logs, then build release.
echo   clean   Clean only this app's release artifacts; keep dependencies.
echo   --help  Show this help.
echo   build   Alias for the default build.
exit /b 0

:run
pushd "%~dp0" || exit /b 1
if /i "%~1"=="clean" goto clean
if /i "%~1"=="full" goto full

:build
set "build_jobs=%NUMBER_OF_PROCESSORS%"
if not defined build_jobs set "build_jobs=8"
echo Building release with %build_jobs% parallel jobs...
cargo build --release --locked -j "%build_jobs%"
goto finish

:clean
cargo clean -p codex-session-probe --release --locked
goto finish

:full
where pwsh.exe >nul 2>&1
if errorlevel 1 goto full_windows_powershell
pwsh.exe -NoProfile -NonInteractive -File "%~dp0scripts\clean_full.ps1"
goto full_done

:full_windows_powershell
powershell.exe -NoProfile -NonInteractive -File "%~dp0scripts\clean_full.ps1"

:full_done
if errorlevel 1 goto finish
goto build

:finish
set "build_exit=%errorlevel%"
popd
exit /b %build_exit%
