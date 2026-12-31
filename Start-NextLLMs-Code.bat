@echo off
setlocal
set "app=%LOCALAPPDATA%\Programs\NextLLMs Code\nextllms-code.exe"
if exist "%app%" (
  start "" "%app%"
  exit /b
)
if exist "%~dp0NextLLMs-Code-0.5.5-Setup.exe" (
  start "" "%~dp0NextLLMs-Code-0.5.5-Setup.exe"
  exit /b
)
echo Setup missing. Run installer\build.ps1 first.
exit /b 1
