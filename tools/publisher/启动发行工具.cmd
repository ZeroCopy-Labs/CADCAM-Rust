@echo off
where pwsh >nul 2>nul
if errorlevel 1 (
  echo PowerShell 7.2 or newer is required. Install it and add it to PATH.
  pause
  exit /b 1
)
pwsh -NoProfile -STA -ExecutionPolicy Bypass -File "%~dp0publisher.ps1"
if errorlevel 1 pause
