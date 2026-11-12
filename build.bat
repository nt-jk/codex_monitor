@echo off
setlocal

if not "%~2"=="" goto usage
if /i "%~1"=="build" goto run
if /i "%~1"=="clean" goto run

:usage
echo Usage: build.bat build ^| clean
echo   build  Build the release executable using Cargo.lock.
echo   clean  Clean only this app's release artifacts; keep dependencies.
exit /b 2

:run
pushd "%~dp0" || exit /b 1
if /i "%~1"=="clean" goto clean
cargo build --release --locked
goto finish

:clean
cargo clean -p codex-session-probe --release --locked

:finish
set "build_exit=%errorlevel%"
popd
exit /b %build_exit%
