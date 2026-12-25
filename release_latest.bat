@echo off
setlocal

call "%~dp0build_cli_with_env.bat"
if errorlevel 1 exit /b 1

for /f %%I in ('powershell -NoProfile -Command "Get-Date -Format yyyyMMdd-HHmm"') do set "RELEASE_STAMP=%%I"

set "RELEASE_DIR=%~dp0dist\releases"
if not exist "%RELEASE_DIR%" mkdir "%RELEASE_DIR%"

copy /Y "%~dp0dist\transit-tracker.exe" "%RELEASE_DIR%\transit-tracker-latest.exe" >nul
if errorlevel 1 exit /b 1

copy /Y "%~dp0dist\transit-tracker.exe" "%RELEASE_DIR%\transit-tracker-%RELEASE_STAMP%.exe" >nul
if errorlevel 1 exit /b 1

echo.
echo Release files updated:
echo   %RELEASE_DIR%\transit-tracker-latest.exe
echo   %RELEASE_DIR%\transit-tracker-%RELEASE_STAMP%.exe
echo.
echo Use transit-tracker-latest.exe as the stable file to copy to your other computers.
