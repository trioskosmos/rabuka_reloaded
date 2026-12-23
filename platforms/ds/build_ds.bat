@echo off
setlocal enabledelayedexpansion

echo === Rabuka DS Build Script ===
echo.

REM Serialise against other builds (see build_3ds.bat for the rationale:
REM concurrent rustc processes exhaust this host's commit budget and die
REM with misleading allocation failures). Bounded so a stuck build cannot
REM hang forever.
echo [0/4] Waiting for other builds to finish...
set /a BUILD_WAIT=0
:wait_rustc
tasklist /FI "IMAGENAME eq rustc.exe" 2>nul | find /i "rustc.exe" >nul
if errorlevel 1 goto rustc_free
set /a BUILD_WAIT+=5
if !BUILD_WAIT! GEQ 600 (
    echo [0/4] [WARN] rustc still running after !BUILD_WAIT!s - continuing anyway
    goto rustc_free
)
ping -n 6 127.0.0.1 >nul
goto wait_rustc
:rustc_free
if !BUILD_WAIT! GTR 0 echo [0/4] Waited !BUILD_WAIT!s for the other build to finish

REM Toolchain locations. Wonderful lives in the devkitPro msys2 tree on
REM this machine (/opt/wonderful in MSYS2 paths); the target JSON's linker
REM specs already spell that Windows path out.
if not defined WONDERFUL_TOOLCHAIN set WONDERFUL_TOOLCHAIN=C:\devkitPro\msys2\opt\wonderful
if not defined BLOCKSDS set BLOCKSDS=%WONDERFUL_TOOLCHAIN%\thirdparty\blocksds\core
REM A temp target dir: rustc deletes a .tmp archive dir on every link and
REM this host denies RemoveDirectory under C:\ and OneDrive (see AGENTS.md).
if not defined CARGO_TARGET_DIR set CARGO_TARGET_DIR=%TEMP%\rabuka_ds_target

echo [1/4] Wonderful: %WONDERFUL_TOOLCHAIN%
echo       BlocksDS: %BLOCKSDS%
echo       Target:   %CARGO_TARGET_DIR%
if not exist "%BLOCKSDS%\libs\libnds\lib\libnds9.a" (
    echo [FAIL] libnds9.a not found under %BLOCKSDS%. Set BLOCKSDS to the BlocksDS core dir.
    pause
    exit /b 1
)
REM Local multiplayer needs the dswifi ARM7 core (prebuilt in the SDK
REM source tree at sys/arm7/main_core; build with `make dswifi` there
REM and copy arm7_dswifi.elf into %BLOCKSDS%\sys\arm7\main_core\).
if not exist "%BLOCKSDS%\sys\arm7\main_core\arm7_dswifi.elf" (
    echo [FAIL] dswifi ARM7 core not found under %BLOCKSDS%\sys\arm7\main_core.
    echo       Build it: cd ...\blocksds\sys\arm7\main_core ^&^& make dswifi
    pause
    exit /b 1
)
if not exist "C:\devkitPro\tools\bin\ndstool.exe" (
    echo [FAIL] ndstool not found at C:\devkitPro\tools\bin\ndstool.exe
    pause
    exit /b 1
)

REM The Wonderful gcc driver needs its bin dirs (and the msys2 runtime,
REM appended LAST so System32 link.exe is not shadowed) on PATH, or it dies
REM with STATUS_DLL_NOT_FOUND before printing anything.
set "PATH=%WONDERFUL_TOOLCHAIN%\toolchain\gcc-arm-none-eabi\bin;%WONDERFUL_TOOLCHAIN%\bin;%PATH%;C:\devkitPro\msys2\usr\bin;"

echo [2/4] Building rabuka_ds (nightly, build-std, custom DS target)...
cd /d "%~dp0"
REM font16_gen.rs / icons16_gen.rs are NOT tracked (unlike jp_font_gen.rs
REM and texticons_gen.rs), and nothing else builds them - a fresh clone had
REM no such files and could not compile. Generate them on demand.
if not exist "%~dp0src\font16_gen.rs" (
    echo [2/4] Generating src\font16_gen.rs...
    py -3 "%~dp0..\..\tools\bake_ds_font16.py"
    if errorlevel 1 (
        echo font16 bake FAILED.
        pause
        exit /b 1
    )
)
if not exist "%~dp0src\icons16_gen.rs" (
    echo [2/4] Generating src\icons16_gen.rs...
    py -3 "%~dp0..\..\tools\bake_ds_icons16.py"
    if errorlevel 1 (
        echo icons16 bake FAILED.
        pause
        exit /b 1
    )
)
cargo +nightly build --release -Zjson-target-spec
if %errorlevel% neq 0 (
    echo Build FAILED.
    pause
    exit /b 1
)
echo [2/4] Build succeeded

set "ELF=%CARGO_TARGET_DIR%\armv5te-nintendo-ds-newlibeabi\release\rabuka_ds.elf"
if not exist "%ELF%" (
    echo [FAIL] ELF not found at %ELF%
    pause
    exit /b 1
)

echo [3/4] Packing ROM...
if not exist "%~dp0output" mkdir "%~dp0output"

REM Freshness gate (mirrors the 3DS :need_bake): baked/ is packed into the
REM NitroFS verbatim, so a stale bake silently ships old card art, names,
REM ability text or fonts. Sources: cards.json, abilities.json, deck txt and
REM the card webp art. Regenerate with the bake_ds_* tools in tools/.
powershell -NoProfile -Command "$src=@('%~dp0..\..\cards\cards.json','%~dp0..\..\cards\abilities.json'); $d='%~dp0..\..\web_ui\decks'; if(Test-Path $d){$src += Get-ChildItem $d -Filter '*.txt' | ForEach-Object FullName}; $w='%~dp0..\..\web_ui\img\cards_webp'; if(Test-Path $w){$src += (Get-ChildItem $w -Filter '*.webp' | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName}; $dst='%~dp0baked'; if(-not (Test-Path $dst)){exit 1}; $newest=(Get-ChildItem $dst -Recurse -File | Measure-Object LastWriteTime -Maximum).Maximum; foreach($s in $src){if((Test-Path $s) -and (Get-Item $s).LastWriteTime -gt $newest){exit 1}}; exit 0"
if errorlevel 1 (
    echo [FAIL] platforms\ds\baked is missing or older than its sources.
    echo        Regenerate it (py -3), from tools\:
    echo          bake_ds_card_art.py bake_ds_ability_en.py bake_ds_jp_font.py bake_ds_names.py
    echo          bake_ds_texticons.py bake_ds_font16.py bake_ds_icons16.py
    echo        Set RABUKA_DS_SKIP_BAKE_CHECK=1 to pack anyway.
    if not "%RABUKA_DS_SKIP_BAKE_CHECK%"=="1" (
        pause
        exit /b 1
    )
)

REM -d packs the baked/ dir as NitroFS (cards_fronts.bin card art;
REM regenerate with: py -3 ..\..\tools\bake_ds_card_art.py)
"C:\devkitPro\tools\bin\ndstool.exe" -c "%~dp0output\rabuka_ds.nds" -9 "%ELF%" -7 "%BLOCKSDS%\sys\arm7\main_core\arm7_dswifi.elf" -d "%~dp0baked"
if %errorlevel% neq 0 (
    echo ROM packing FAILED.
    pause
    exit /b 1
)

echo [4/4] Stamping NitroFS! marker (devkitPro ndstool omits it; libnds
echo       cart-protocol NitroFS requires it after the FAT)...
py -3 "%~dp0..\..\tools\patch_nitrofs_magic.py" "%~dp0output\rabuka_ds.nds"
if %errorlevel% neq 0 (
    echo Marker patch FAILED.
    pause
    exit /b 1
)

echo [4/4] Done: output\rabuka_ds.nds
echo       Run in melonDS, e.g.:
echo         "C:\Users\trios\Downloads\melonDS-1.1-windows-x86_64\melonDS.exe" "%~dp0output\rabuka_ds.nds"
pause
exit /b 0
