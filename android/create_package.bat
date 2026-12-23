@echo off
REM Rabuka Reloaded - Android Package Creator (Windows)
REM Run this to create a transfer package for Android.
REM setup_termux.sh builds an extracted package in place, so the archive is
REM laid out as engine/ + web_ui/ + cards/ + the android scripts at its root.
setlocal

for %%i in ("%~dp0..") do set "REPO_ROOT=%%~fi"
set "PACKAGE_DIR=%REPO_ROOT%\android_package"
REM Locale-independent date stamp (the old %DATE:~10,4%... assumed US order).
for /f %%i in ('powershell -NoProfile -Command "Get-Date -Format yyyyMMdd"') do set "STAMP=%%i"
if not defined STAMP set "STAMP=unknown"
set "PACKAGE_NAME=rabuka_android_%STAMP%.tar.gz"

echo Creating Android transfer package...

REM Clean previous package
if exist "%PACKAGE_DIR%" rmdir /s /q "%PACKAGE_DIR%"
mkdir "%PACKAGE_DIR%"

echo Copying engine source...
robocopy "%REPO_ROOT%\engine" "%PACKAGE_DIR%\engine" /E /XD target .git /NFL /NDL /NJH /NJS /NP >nul
if errorlevel 8 exit /b 1

echo Copying web_ui...
robocopy "%REPO_ROOT%\web_ui" "%PACKAGE_DIR%\web_ui" /E /XD node_modules .git /NFL /NDL /NJH /NJS /NP >nul
if errorlevel 8 exit /b 1

echo Copying cards...
robocopy "%REPO_ROOT%\cards" "%PACKAGE_DIR%\cards" /E /XD __pycache__ .git /NFL /NDL /NJH /NJS /NP >nul
if errorlevel 8 exit /b 1

echo Copying Android scripts...
copy /Y "%REPO_ROOT%\android\setup_termux.sh" "%PACKAGE_DIR%\" >nul
copy /Y "%REPO_ROOT%\android\start_android.sh" "%PACKAGE_DIR%\" >nul
copy /Y "%REPO_ROOT%\android\README_ANDROID.md" "%PACKAGE_DIR%\" >nul

echo Creating transfer instructions...
set "INSTR=%PACKAGE_DIR%\TRANSFER_INSTRUCTIONS.txt"
> "%INSTR%" echo TRANSFER TO ANDROID (Windows):
>>"%INSTR%" echo.
>>"%INSTR%" echo Option 1: ADB (USB Debugging)
>>"%INSTR%" echo 1. Enable Developer Options - USB Debugging on Android
>>"%INSTR%" echo 2. Connect phone via USB
>>"%INSTR%" echo 3. Run: adb push %PACKAGE_NAME% /sdcard/Download/
>>"%INSTR%" echo 4. In Termux:
>>"%INSTR%" echo    cd /sdcard/Download
>>"%INSTR%" echo    mkdir -p rabuka_package
>>"%INSTR%" echo    tar -xzf %PACKAGE_NAME% -C rabuka_package
>>"%INSTR%" echo    cd rabuka_package
>>"%INSTR%" echo    ./setup_termux.sh
>>"%INSTR%" echo.
>>"%INSTR%" echo Option 2: Cloud Storage
>>"%INSTR%" echo 1. Upload %PACKAGE_NAME% to Google Drive / Dropbox / etc.
>>"%INSTR%" echo 2. Download on Android (Files app)
>>"%INSTR%" echo 3. In Termux:
>>"%INSTR%" echo    cd ~/storage/downloads
>>"%INSTR%" echo    mkdir -p rabuka_package
>>"%INSTR%" echo    tar -xzf %PACKAGE_NAME% -C rabuka_package
>>"%INSTR%" echo    cd rabuka_package
>>"%INSTR%" echo    ./setup_termux.sh
>>"%INSTR%" echo.
>>"%INSTR%" echo Option 3: Local Network (Termux + Python)
>>"%INSTR%" echo 1. In Termux: pkg install python
>>"%INSTR%" echo 2. On PC, from the folder holding the tarball: python -m http.server 8000
>>"%INSTR%" echo 3. In Termux: cd /sdcard/Download
>>"%INSTR%" echo    wget http://PC_IP:8000/%PACKAGE_NAME%
>>"%INSTR%" echo    mkdir -p rabuka_package
>>"%INSTR%" echo    tar -xzf %PACKAGE_NAME% -C rabuka_package
>>"%INSTR%" echo    cd rabuka_package
>>"%INSTR%" echo    ./setup_termux.sh

echo.
echo ==========================================
echo Package folder ready: %PACKAGE_DIR%
echo ==========================================
echo.
echo To create the tarball (requires tar/gzip - use WSL or Git Bash):
echo   tar -czf %PACKAGE_NAME% -C "%PACKAGE_DIR%" --exclude=target --exclude=.git .
echo.
echo Then transfer %PACKAGE_NAME% to Android using one of the methods above.
pause
