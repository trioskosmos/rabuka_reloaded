@echo off
setlocal
set "ROOT=%~dp0..\.."
set "WINUAE=%ROOT%\research\games\amiga\vscode-amiga-debug\bin\win32\winuae-gdb.exe"
set "DH0=%~dp0output\dh0"

if not exist "%DH0%\rabuka.exe" (
    echo rabuka.exe not found in %DH0%. Run build_amiga.sh first.
    pause
    exit /b 1
)

"%WINUAE%" ^
  -s use_gui=no ^
  -s win32.nonotificationicon=yes ^
  -s cpu_model=68000 ^
  -s cpu_speed=real ^
  -s chipset=ocs ^
  -s chipmem_size=1 ^
  -s bogomem_size=2 ^
  -s fastmem_size=2 ^
  -s filesystem2=rw,DH0:DH0:%DH0%,0 ^
  -s gfx_width=640 ^
  -s gfx_height=512
