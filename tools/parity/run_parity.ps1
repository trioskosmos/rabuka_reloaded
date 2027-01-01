# Run one parity script through BOTH engines and diff the normalized dumps.
# Contract: docs/PARITY_HARNESS_DESIGN.md.
#
#   powershell -File tools/parity/run_parity.ps1 -Script 02_two_plays
#
# Builds the C dump tool (make parity-dump) and the Rust bin (cargo run), runs
# them on the same deck files and script, then calls tools/parity_harness.py.
# Exit code is the differ's: 0 identical, 1 divergence, 2 malformed dump.
param(
    [string]$Script = "01_ceremony_pass",
    [string]$Deck1 = "mirror",
    [string]$Deck2 = "mirror"
)
$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$parity = Join-Path $repo "tools\parity"
$cDir = Join-Path $repo "engine_c_wip"
$rDir = Join-Path $repo "engine"
$bash = "C:\devkitPro\msys2\usr\bin\bash.exe"
$out = Join-Path $env:TEMP "rb_parity"
New-Item -ItemType Directory -Force $out | Out-Null

$deck1 = Join-Path $parity "decks\$Deck1.txt"
$deck2 = Join-Path $parity "decks\$Deck2.txt"
$script = Join-Path $parity "scripts\$Script.txt"
foreach ($f in @($deck1, $deck2, $script)) {
    if (-not (Test-Path $f)) { throw "missing input: $f" }
}

# C dump tool (incremental make). The MSYS login shell starts in $HOME, so the
# directory is given explicitly in MSYS form (/c/Users/...).
$cMsys = "/" + $cDir.Substring(0, 1).ToLower() + ($cDir.Substring(2) -replace '\\', '/')
Push-Location $cDir
try {
    & $bash -lc "cd '$cMsys' && make parity-dump" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "make parity-dump failed" }
    ./rb_engine_parity_dump.exe --deck1 $deck1 --deck2 $deck2 --script $script --out (Join-Path $out "c.jsonl") | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "C dump failed" }
} finally { Pop-Location }

# Rust dump bin.
Push-Location $rDir
try {
    if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $env:TEMP "rabuka_target" }
    cargo run --quiet -p rabuka_bins --bin parity_dump -- --deck1 $deck1 --deck2 $deck2 --script $script --out (Join-Path $out "rust.jsonl")
    if ($LASTEXITCODE -ne 0) { throw "Rust dump failed" }
} finally { Pop-Location }

py -3 (Join-Path $repo "tools\parity_harness.py") --diff (Join-Path $out "rust.jsonl") (Join-Path $out "c.jsonl")
exit $LASTEXITCODE
