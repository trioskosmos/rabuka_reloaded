@echo off
setlocal
echo === Rabuka DS Multiplayer Test (melonDS x2) ===
echo.

REM melonDS 1.1 has no config/CLI auto-host (checked upstream source:
REM the LAN session only starts from the System > Multiplayer dialogs),
REM so the two dialog clicks below are irreducible. Everything else -
REM two isolated instances, player names, ROM load - is done here.
REM Mirrors platforms\3ds\test_3ds_mp.bat (Azahar x2).
if not defined MELONDS_EXE set MELONDS_EXE=C:\Users\trios\Downloads\melonDS-1.1-windows-x86_64\melonDS.exe
set "ROM=%~dp0output\rabuka_ds.nds"
set "BASE=%TEMP%\rabuka_ds_mp"

if not exist "%MELONDS_EXE%" (
    echo [FAIL] melonDS not found at %MELONDS_EXE%
    echo        Set MELONDS_EXE to your melonDS.exe and re-run.
    pause
    exit /b 1
)
if not exist "%ROM%" (
    echo [FAIL] ROM not found at %ROM%
    echo        Build it first: platforms\ds\build_ds.bat
    pause
    exit /b 1
)
for %%I in ("%MELONDS_EXE%") do set "MELON_DIR=%%~dpI"

REM Seeder: ensures [LAN] PlayerName/HostNumPlayers in each instance toml
REM (dialog prefill), preserving any existing settings (keyboard, geometry).
set "SEED=%BASE%\seed_lan.ps1"
> "%SEED%" echo param([string]$Toml,[string]$Name)
>> "%SEED%" echo $t = Get-Content -LiteralPath $Toml -Raw -ErrorAction SilentlyContinue
>> "%SEED%" echo if (-not $t) { $t = '' }
>> "%SEED%" echo function Set-Key([string]$body,[string]$key,[string]$val) {
>> "%SEED%" echo     if ($body -match ('(?m)^' + $key + '\s*=')) { return ($body -replace ('(?m)^' + $key + '\s*=.*'), ($key + ' = ' + $val)) }
>> "%SEED%" echo     return ($body -replace '\[LAN\]', ('[LAN]' + [Environment]::NewLine + $key + ' = ' + $val))
>> "%SEED%" echo }
>> "%SEED%" echo if ($t -match '\[LAN\]') {
>> "%SEED%" echo     $t = Set-Key $t 'PlayerName' ('"' + $Name + '"')
>> "%SEED%" echo     $t = Set-Key $t 'HostNumPlayers' '2'
>> "%SEED%" echo } else {
>> "%SEED%" echo     $t = $t + '[LAN]' + [Environment]::NewLine + 'PlayerName = "' + $Name + '"' + [Environment]::NewLine + 'HostNumPlayers = 2' + [Environment]::NewLine
>> "%SEED%" echo }
>> "%SEED%" echo Set-Content -LiteralPath $Toml -Value $t -Encoding ASCII

for %%S in (host client) do (
    if not exist "%BASE%\%%S" mkdir "%BASE%\%%S"
    if not exist "%BASE%\%%S\melonDS.exe" copy /y "%MELONDS_EXE%" "%BASE%\%%S\melonDS.exe" >nul
    if not exist "%BASE%\%%S\melonDS.toml" (
        if exist "%MELON_DIR%melonDS.toml" copy /y "%MELON_DIR%melonDS.toml" "%BASE%\%%S\melonDS.toml" >nul
    )
)
powershell -NoProfile -ExecutionPolicy Bypass -File "%SEED%" -Toml "%BASE%\host\melonDS.toml" -Name RabukaHost
powershell -NoProfile -ExecutionPolicy Bypass -File "%SEED%" -Toml "%BASE%\client\melonDS.toml" -Name RabukaClient

echo Starting HOST instance...
start "melonDS Host" "%BASE%\host\melonDS.exe" "%ROM%"
echo Starting CLIENT instance...
start "melonDS Client" "%BASE%\client\melonDS.exe" "%ROM%"
echo.
echo Both instances launched with the ROM loaded!
echo 1. HOST window:  System - Multiplayer - Host LAN game - OK (prefilled)
echo 2. CLIENT window: System - Multiplayer - Join LAN game - Direct connect... - 127.0.0.1 - OK
echo    (same-machine discovery cannot work: both instances bind UDP 7063,
echo     so use Direct connect to 127.0.0.1, which talks to the host on 7064.)
echo 3. Both ROMs: pick a language, then Local MP.
echo    HOST window ROM role: Host.  CLIENT window ROM role: Join.
echo 4. Both pick a deck (A on the first deck). The match starts on BOTH
echo    consoles together - neither side can enter alone any more.
pause
exit /b 0
