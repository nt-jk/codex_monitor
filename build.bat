@echo off
setlocal
rem Build helper only; it never starts or stops the monitor or the Codex daemon.

if not "%~2"=="" goto usage
if "%~1"=="" goto run
if /i "%~1"=="full" goto run
if /i "%~1"=="clean" goto run
if /i "%~1"=="--help" goto help

:usage
call :help
exit /b 2

:help
echo Usage: build.bat [full ^| clean ^| --help]
echo   (none)  Build CLI, TUI, web and desktop release binaries using Cargo.lock.
echo   full    Run cargo clean, preserve data/logs, then build release.
echo   clean   Clean only this app's release artifacts; keep dependencies.
echo   --help  Show this help.
exit /b 0

rem Resolve relative paths from this script's directory, regardless of the caller's CWD.
:run
pushd "%~dp0" || exit /b 1
if /i "%~1"=="clean" goto clean
if /i "%~1"=="full" goto full

rem Use locked dependencies and return Cargo's exit code through the finish label.
:build
set "build_jobs=%NUMBER_OF_PROCESSORS%"
if not defined build_jobs set "build_jobs=8"
echo Building release with %build_jobs% parallel jobs...
cargo build --release --locked --features desktop -j "%build_jobs%"
goto finish

:clean
cargo clean -p codex-session-probe --release --locked
goto finish

rem Preserve portable data/logs before cleaning; abort the build if preservation fails.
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
