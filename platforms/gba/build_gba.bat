@echo off
REM Build the Rabuka GBA port and produce a .gba ROM.
REM
REM Requirements:
REM   - Rust nightly (rustup), e.g. cargo +nightly
REM   - agb crate (pulled by platforms\gba\Cargo.toml)
REM   - agb-gbafix  (cargo install agb-gbafix)
REM
REM Builds to %CARGO_TARGET_DIR%\thumbv4t-none-eabi\release\rabuka_gba
REM (CARGO_TARGET_DIR defaults to this platform's target/ below).
setlocal enabledelayedexpansion
REM Fix link.exe shadowing: devkitPro msys2 provides a Unix 'link' (hardlink util)
REM that shadows MSVC's link.exe on PATH, breaking cargo's host build scripts.
set "PATH=%PATH:C:\devkitPro\msys2\usr\bin;=%"
set "PATH=%PATH:C:\devkitPro\msys2\mingw64\bin;=%"
set "PATH=%PATH:C:\devkitPro\msys2\mingw32\bin;=%"
set "PATH=%PATH:C:/devkitPro/msys2/usr/bin;=%"
cd /d "%~dp0..\.."

REM Bake per-deck card data into the engine (keeps load_two_decks() in sync).
py -3 tools\bake_deck_cards.py
if errorlevel 1 (
    echo.
    echo FAILED: tools\bake_deck_cards.py
    exit /b 1
)

REM Bake GBA card art (8bpp tiles + palette) from the 3DS PNG cache.
cd /d "%~dp0..\.."
py -3 tools\bake_card_art.py
if errorlevel 1 (
    echo.
    echo FAILED: tools\bake_card_art.py
    exit /b 1
)

cd /d "%~dp0"
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%~dp0target"

REM build-std provides target-specific core/alloc. Must be invoked with the
REM explicit -Z flags; the config in .cargo\config.toml handles target + gba.ld.
REM Host linker: prefer the MSVC nightly when Visual Studio Build Tools are
REM installed (rustc finds Build Tools' own link.exe/LIB even when link.exe is
REM not on PATH); only fall back to the GNU nightly host when no VS/MSVC exists.
set "PF86=%ProgramFiles(x86)%"
set "PF=%ProgramFiles%"
set "VS_MSVC="
for %%R in ("%PF86%\Microsoft Visual Studio" "%PF%\Microsoft Visual Studio") do (
  if exist "%%~R" for /d %%V in ("%%~R\*") do (
    if not defined VS_MSVC for /d %%E in ("%%~V\*") do (
      if not defined VS_MSVC if exist "%%~E\VC\Tools\MSVC" set "VS_MSVC=%%~E"
    )
  )
)
if not defined VS_MSVC (
  echo [INFO] Visual Studio Build Tools not found, using GNU toolchain for host build
  rustup toolchain list 2>nul | findstr /c:"nightly-x86_64-pc-windows-gnu" >nul
  if errorlevel 1 rustup toolchain install nightly-x86_64-pc-windows-gnu --no-self-update
  cargo +nightly-x86_64-pc-windows-gnu build --release -Z build-std=core,alloc -Zbuild-std-features=compiler-builtins-mem
) else (
  rustup component add rust-src --toolchain nightly-x86_64-pc-windows-msvc >nul 2>&1
  cargo +nightly build --release -Z build-std=core,alloc -Zbuild-std-features=compiler-builtins-mem
)
if errorlevel 1 (
    echo.
    echo Build failed.
    exit /b 1
)

if not exist "%~dp0output" mkdir "%~dp0output"

REM agb-gbafix fails on OneDrive paths (file-mapping error 1224).
REM Workaround: copy ELF to local temp, fix there, copy back.
set "TMP_GBABUILD=%TEMP%\rabuka_gba_build"
if not exist "%TMP_GBABUILD%" mkdir "%TMP_GBABUILD%"
copy /Y "%CARGO_TARGET_DIR%\thumbv4t-none-eabi\release\rabuka_gba" "%TMP_GBABUILD%\rabuka_gba" >nul
agb-gbafix "%TMP_GBABUILD%\rabuka_gba" -o "%TMP_GBABUILD%\rabuka_gba.gba"
if errorlevel 1 (
    echo.
    echo agb-gbafix failed.
    exit /b 1
)
REM Deploy the ROM to output\. An emulator holding the previous ROM
REM memory-maps it, and Windows refuses to overwrite a mapped section
REM ("The requested operation cannot be performed on a file with a
REM user-mapped section open") — the build then reported failure even
REM though the ROM was perfectly good, sitting in %TMP_GBABUILD%.
REM Retry, then delete-and-retry, then degrade to a warning instead of
REM failing the build: the artifact exists either way.
set "ROM_SRC=%TMP_GBABUILD%\rabuka_gba.gba"
set "ROM_DST=%~dp0output\rabuka_gba.gba"
set "ROM_DEPLOYED=0"
for /L %%I in (1,1,10) do (
  if "!ROM_DEPLOYED!"=="0" (
    copy /Y "%ROM_SRC%" "%ROM_DST%" >nul 2>&1 && set "ROM_DEPLOYED=1"
    if "!ROM_DEPLOYED!"=="0" (
      ping -n 2 127.0.0.1 >nul
    )
  )
)
if "!ROM_DEPLOYED!"=="0" (
  del /F /Q "%ROM_DST%" >nul 2>&1
  copy /Y "%ROM_SRC%" "%ROM_DST%" >nul 2>&1 && set "ROM_DEPLOYED=1"
)
if "!ROM_DEPLOYED!"=="1" (
  echo.
  echo Built output\rabuka_gba.gba
) else (
  echo.
  echo WARNING: could not overwrite %ROM_DST% — an emulator still has it open.
  echo          The ROM WAS built and is here:
  echo            %ROM_SRC%
  echo          Close the emulator and copy it over manually.
)

echo.
pause
