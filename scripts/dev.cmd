@echo off
rem Double-click to run the live dev app. See dev.ps1.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0dev.ps1" %*
if errorlevel 1 pause
