@echo off
setlocal
set "MAME=C:\Emulators\CDi\MAME\mame.exe"
set "ROMS=C:\Emulators\CDi\MAME\roms"
set "DISC=%~dp0output\rabuka.cue"
set "NVRAM=%TEMP%\cdi_play\nvram"
if not exist "%NVRAM%" mkdir "%NVRAM%"
"%MAME%" cdimono1 -rompath "%ROMS%" -cdrom "%DISC%" -nvram_directory "%NVRAM%" -window -skip_gameinfo
