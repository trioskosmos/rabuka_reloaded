<#
.SYNOPSIS
Canonical paired both-seats benchmark across the 6-deck core suite.
.EXAMPLE
.\scripts\bench.ps1 -BotA v18 -BotB v15 -GamesPerSeat 100 -Seed 11
#>
param(
    [string]$BotA = "v15",
    [string]$BotB = "v8",
    [int]$GamesPerSeat = 100,
    [int]$Seed = 11
)

$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
if (-not $env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR = Join-Path $env:TEMP "rabuka_target"
}

Write-Host "Building bot_arena (--profile arena)..."
$b = Start-Process -FilePath "cargo" -WorkingDirectory (Join-Path $Root "engine") `
    -ArgumentList "test","--no-run","--profile","arena","--bin","bot_arena" `
    -NoNewWindow -Wait -PassThru `
    -RedirectStandardError "$env:TEMP\bench_build.err" `
    -RedirectStandardOutput "$env:TEMP\bench_build.out"
if ($b.ExitCode -ne 0) {
    Get-Content "$env:TEMP\bench_build.err" | Select-Object -Last 30
    exit $b.ExitCode
}

$Bin = Join-Path $env:CARGO_TARGET_DIR "arena\bot_arena.exe"
$TmpDir = Join-Path $env:TEMP ("rabuka_bench_" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Path $TmpDir | Out-Null

$Decks = @(
    "aqours_cup",
    "5CP3Z idou",
    "nijigaku_cup",
    "hasunosora_cup",
    "muse_cup",
    "aiscream 37PMZ"
)

try {
    Write-Host "Running paired both-seats: $BotA vs $BotB ($GamesPerSeat games/seat = $($GamesPerSeat*2)/deck, seed=$Seed)"
    $i = 0
    foreach ($deck in $Decks) {
        $i++
        $p1 = Start-Process -FilePath $Bin -WorkingDirectory (Join-Path $Root "engine") `
            -ArgumentList $BotA,$BotB,"10",('"' + $deck + '"'),"--games","$GamesPerSeat","--seed","$Seed","--outcomes","$TmpDir\d${i}_p1.csv" `
            -NoNewWindow -Wait -PassThru -RedirectStandardError "$TmpDir\d${i}_p1.err" -RedirectStandardOutput "$TmpDir\d${i}_p1.out"
        $p2 = Start-Process -FilePath $Bin -WorkingDirectory (Join-Path $Root "engine") `
            -ArgumentList $BotB,$BotA,"10",('"' + $deck + '"'),"--games","$GamesPerSeat","--seed","$Seed","--outcomes","$TmpDir\d${i}_p2.csv" `
            -NoNewWindow -Wait -PassThru -RedirectStandardError "$TmpDir\d${i}_p2.err" -RedirectStandardOutput "$TmpDir\d${i}_p2.out"
        if ($p1.ExitCode -ne 0 -or $p2.ExitCode -ne 0) {
            throw "bot_arena failed on deck '$deck' (exit $($p1.ExitCode)/$($p2.ExitCode))"
        }
    }

    $deckJson = ($Decks | ConvertTo-Json -Compress)
    @"
import csv, json, os
tmp_dir = r"$TmpDir"
bot_a, bot_b = "$BotA", "$BotB"
decks = json.loads(r'$deckJson')

def score_a(res, a_is_p1):
    r = int(res)
    if r == 0:
        return 0.5
    return (1.0 if r == 1 else 0.0) if a_is_p1 else (1.0 if r == -1 else 0.0)

tot_s = tot_n = tot_d = 0
print(f"\n{'Deck':18s} | {'N':>4s} | {bot_a + ' WR':>8s} | {'Draws':>5s}")
print("-" * 46)
for idx, deck in enumerate(decks, 1):
    s = n = d = 0
    for suf, is_p1 in [("p1", True), ("p2", False)]:
        with open(os.path.join(tmp_dir, f"d{idx}_{suf}.csv"), encoding="utf-8") as f:
            for row in csv.DictReader(f):
                v = score_a(row["result"], is_p1)
                s += v; n += 1
                if v == 0.5: d += 1
    tot_s += s; tot_n += n; tot_d += d
    print(f"{deck:18s} | {n:4d} | {100*s/n:7.2f}% | {d:5d}")
print("-" * 46)
print(f"{'POOLED':18s} | {tot_n:4d} | {100*tot_s/tot_n:7.2f}% | {tot_d:5d}")
"@ | py -3 -
} finally {
    Remove-Item -Recurse -Force $TmpDir -ErrorAction SilentlyContinue
}
