@echo off
setlocal EnableExtensions DisableDelayedExpansion
set "LOGNAME=startup-launch.log"
if /i "%WGPU_BACKEND%"=="dx12" set "LOGNAME=startup-dx12.log"
set "LOG=%~dp0%LOGNAME%"
>"%LOG%" echo Launch %DATE% %TIME%
if errorlevel 1 (
    set "LOG=%TEMP%\%LOGNAME%"
    >"%TEMP%\%LOGNAME%" echo Launch %DATE% %TIME%
)
echo Diagnostic log: "%LOG%"
if defined WGPU_BACKEND set WGPU_BACKEND >>"%LOG%"
ver >>"%LOG%"
"%SystemRoot%\System32\reg.exe" query "HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0" /v ProcessorNameString >>"%LOG%" 2>&1
if not exist "%~dp0cad-app.exe" (
    >>"%LOG%" echo ERROR: cad-app.exe missing next to the diagnostic script.
    exit /b 2
)
pushd "%~dp0"
>>"%LOG%" echo Starting cad-app.exe
"%~dp0cad-app.exe" >>"%LOG%" 2>&1
set "RESULT=%ERRORLEVEL%"
popd
>>"%LOG%" echo Exit %RESULT% at %DATE% %TIME%
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "'Exit code 0x{0:X8}' -f [int]$env:RESULT; Get-CimInstance Win32_VideoController -OperationTimeoutSec 5 | Select-Object Name,DriverVersion | Format-List" >>"%LOG%" 2>&1
exit /b %RESULT%
