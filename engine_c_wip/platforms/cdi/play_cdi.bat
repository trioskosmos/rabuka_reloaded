@echo off
setlocal
set "MAME=C:\Emulators\CDi\MAME\mame.exe"
set "ROMS=C:\Emulators\CDi\MAME\roms"
set "DISC=%~dp0output\rabuka.cue"
set "BOOT=%~dp0autoboot_play.lua"
set "NVRAM=%TEMP%\cdi_play\nvram"
if not exist "%NVRAM%" mkdir "%NVRAM%"
"%MAME%" cdimono1 -rompath "%ROMS%" -cdrom "%DISC%" -nvram_directory "%NVRAM%" -mouse -window -skip_gameinfo -autoboot_script "%BOOT%"
