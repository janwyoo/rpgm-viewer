@echo off
chcp 65001 >nul
pushd "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0install-associations.ps1" -Uninstall
echo.
pause
popd
