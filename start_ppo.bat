@echo off
rem Start (or resume) the consolidated PPO run. Warm-starts from
rem training\run\policy.bin if present; cold-starts otherwise.
rem Stop with stop_ppo.bat. Status with status_ppo.bat.
cd /d "%~dp0"
set PPO_LEAGUE_MIX=0.90,0.05,0.05,0.00
rem epochs 15: halves GPU duty per cycle (4 GB laptop card, shared with games)
"C:\Users\trios\.workbuddy-ai\binaries\python\envs\default\Scripts\python.exe" tools\run_ppo.py --jobs 6 --epochs 30 %*
rem jobs 6: 6 lanes measured FASTER than 12 (5982 vs 5213 steps/s) and halves CPU heat
pause
