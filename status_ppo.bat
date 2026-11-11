@echo off
rem One-glance status: gate history (neural vs v7), the last heartbeat lines,
rem failures in the current run, and whether processes are alive.
cd /d "%~dp0"
echo == gates (higher first number is better) ==
if exist training\run\logs\gates.log type training\run\logs\gates.log
echo.
echo == last 12 heartbeat lines ==
if exist training\run\logs\overnight.log powershell -NoProfile -Command "Get-Content training\run\logs\overnight.log -Tail 12"
echo.
echo == processes ==
tasklist /FI "IMAGENAME eq ppo_collect.exe" | find /i "ppo_collect" >nul && echo collectors: RUNNING || echo collectors: none
tasklist /FI "IMAGENAME eq python.exe" | find /i "python" >nul && echo trainer/orchestrator: python alive || echo trainer: none
pause
