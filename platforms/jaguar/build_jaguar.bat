@echo off
REM ============================================================
REM  Build the Rabuka Jaguar cartridge (.j64) for BigPEmu.
REM
REM  Entry points (both derive their paths from their own location):
REM    c\build_jaguar_win.sh  - Windows host, Git Bash + m68k-elf toolchain
REM    c\build_c.sh          - WSL + m68k-unknown-linux-gnu-gcc
REM
REM  This wrapper runs the Windows-native one when bash is available.
REM ============================================================
setlocal

set "WIN_SCRIPT=%~dp0c\build_jaguar_win.sh"
set "WSL_SCRIPT=%~dp0c\build_c.sh"

if not exist "%WIN_SCRIPT%" (
  echo [Rabuka Jaguar] Missing %WIN_SCRIPT%
  pause
  exit /b 1
)

where bash >nul 2>&1
if errorlevel 1 (
  echo [Rabuka Jaguar] bash not found. Under WSL run: bash %WSL_SCRIPT%
  pause
  exit /b 1
)

echo.
echo [Rabuka Jaguar] Building cartridge via c\build_jaguar_win.sh...
echo.
bash "%WIN_SCRIPT%"
if errorlevel 1 (
  echo [Rabuka Jaguar] Build FAILED.
  pause
  exit /b 1
)

if exist "C:\Emulators\BigPEmu\BigPEmu.exe" (
  start "" "C:\Emulators\BigPEmu\BigPEmu.exe" "C:\Emulators\BigPEmu\rabuka_jag_native.j64"
) else (
  echo [Rabuka Jaguar] BigPEmu not found; cartridge is in c\output\.
)
pause
