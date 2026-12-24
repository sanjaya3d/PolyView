@echo off
cd /d "%~dp0"
cargo build --release --workspace
if errorlevel 1 goto failed
if not exist dist mkdir dist
copy /y target\release\model-viewer.exe dist\Polyview.exe >nul
copy /y target\release\polyview_thumbs.dll dist\polyview_thumbs.dll >nul
set "NSIS=%ProgramFiles(x86)%\NSIS\makensis.exe"
if not exist "%NSIS%" goto nonsis
"%NSIS%" installer\polyview.nsi
if errorlevel 1 goto failed
echo.
echo Done. Your installer is dist\Polyview-Setup.exe
pause
exit /b 0
:nonsis
echo.
echo App built. To make the installer, install NSIS from https://nsis.sourceforge.io
echo then run this file again.
pause
exit /b 0
:failed
echo.
echo Build failed. Copy the error text above.
pause
exit /b 1
