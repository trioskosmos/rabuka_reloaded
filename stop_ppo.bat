@echo off
rem Stop the PPO run: kills the orchestrator python AND its whole child tree
rem (collectors, trainer, gate arena) via the real Windows pid recorded in
rem training\run\.lock\pid, then removes the lock. Safe if nothing is running.
cd /d "%~dp0"
if not exist "training\run\.lock\pid" (
    echo no run is active. sweeping orphans anyway.
    taskkill /F /IM ppo_collect.exe >nul 2>&1
    taskkill /F /IM bot_arena.exe >nul 2>&1
    exit /b 0
)
set /p PID=<"training\run\.lock\pid"
taskkill /PID %PID% /T /F
taskkill /F /IM ppo_collect.exe >nul 2>&1
taskkill /F /IM bot_arena.exe >nul 2>&1
rmdir /s /q "training\run\.lock" >nul 2>&1
echo stopped.
