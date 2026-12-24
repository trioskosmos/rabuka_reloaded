@echo off
setlocal
set "MAME=C:\Emulators\CDi\MAME\mame.exe"
set "ROMS=C:\Emulators\CDi\MAME\roms"
set "DISC=%~dp0output\rabuka.cue"
set "BOOT=%~dp0autoboot_play.lua"
set "CFG=%~dp0mame_cfg"
set "NVRAM=%TEMP%\cdi_play\nvram"
if not exist "%NVRAM%" mkdir "%NVRAM%"
echo Controls: Arrow Keys / Mouse = D-pad ^| Z / Enter / Left-Click = A ^| X / Right-Click = B ^| C = START
"%MAME%" cdimono1 -rompath "%ROMS%" -cdrom "%DISC%" -cfg_directory "%CFG%" -nvram_directory "%NVRAM%" -mouse -window -skip_gameinfo -autoboot_script "%BOOT%"
