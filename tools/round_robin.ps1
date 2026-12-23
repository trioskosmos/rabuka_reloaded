# tools/round_robin.ps1 - the ladder's top rung against every bot in the
# registry, both seats.
#
# `bot_arena v15 v8` is a near-mirror: both seats share the same live set and
# mulligan, so a win rate there is a statement about the Main phase alone. The
# question this answers is whether the rung's edge is real or a property of
# that pairing, by playing it against the other registered bots.
#
# Both seats are run, because a first/second asymmetry in ANY of these pairings
# would otherwise be read as skill.

param([int]$Games = 1200, [int]$Seed = 11)

$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root "engine\target" }
$arena = Join-Path $targetDir "release\bot_arena.exe"
$outDir = Join-Path $root "test_output\ladder"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$results = Join-Path $outDir "round_robin.txt"
Set-Location (Join-Path $root "engine")

$opponents = @("v7", "v8", "v11", "v18")

function Run {
    param([string]$P1, [string]$P2)
    $a = & $arena $P1 $P2 $Games "5CP3Z idou" --games $Games --seed $Seed 2>&1 | Out-String
    $rec = [regex]::Match($a, "P1\((\w+)\)\s+(\d+)\s+-\s+P2\((\w+)\)\s+(\d+)")
    if (-not $rec.Success) { return "FAILED" }
    $name = $rec.Groups[1].Value
    $w = [int]$rec.Groups[2].Value
    # Group 3 is P2's NAME and group 4 is P2's score: reading the name threw
    # on the int cast, so $l was $null, $n collapsed to $w, and every pairing
    # printed a 100% win rate.
    $l = [int]$rec.Groups[4].Value
    $opp_name = $rec.Groups[3].Value
    $n = $w + $l
    "{0,-10} {1,5}-{2,-5} {3,6}%  (n={4})" -f "$name vs $opp_name", $w, $l,
        [math]::Round(100.0 * $w / $n, 2), $n
}

"$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')  round robin: games=$Games seed=$Seed" | Add-Content $results
foreach ($opp in $opponents) {
    $line = Run "v15" $opp
    "$line" | Add-Content $results
    "$line"
    $rev = Run $opp "v15"
    "$rev  (reversed)" | Add-Content $results
    "$rev  (reversed)"
}
"$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')  round robin done" | Add-Content $results
