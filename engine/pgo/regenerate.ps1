<#
.SYNOPSIS
  Regenerate the engine PGO profile and validate it.

.DESCRIPTION
  Runs the pipeline documented in engine/Cargo.toml:
    1. instrumented release build      (-Cprofile-generate)
    2. corpus training run             (per-PID LLVM_PROFILE_FILE)
    3. llvm-profdata merge             -> engine/pgo/merged.profdata
    4. plain and profile-use release builds
    5. paired interleaved measurement  (prints the median plain/PGO ratio)

  Only this script is committed: the merged profile is git-ignored
  (engine/pgo/*.profdata) and must be regenerated locally per machine and
  per significant engine change - a stale profile was measured at ~5-15%
  instead of the ~40-47% a fresh one buys (docs/PERF_ENGINE_COMBINED.md 4.5).

  All build artifacts go to target dirs under %TEMP%: this checkout lives on
  OneDrive, where rustc's temp-archive cleanup is denied, so a default target
  dir fails. Requires the llvm-tools-preview component (for llvm-profdata);
  pass -LlvmProfdata if it is not in the rustup sysroot or on PATH.

.PARAMETER Games
  Games per deck for the training run (default 10; the corpus has 1000+ decks).

.PARAMETER Jobs
  Worker threads for the training run (default 4).

.PARAMETER Pairs
  Interleaved pairs for the validation step (default 10).

.PARAMETER ValidateGames
  Games per validation pair (default 2000).

.PARAMETER Deck
  Deck used for the validation pairs (default 117D32).

.PARAMETER LlvmProfdata
  Explicit path to llvm-profdata(.exe).

.PARAMETER PlainExe / PgoExe
  Validate these two binaries instead of the ones the build steps produce.

.PARAMETER SkipBuild / SkipTraining / SkipMerge / SkipValidate
  Run only part of the pipeline (for re-measuring an existing pair).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File engine/pgo/regenerate.ps1

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File engine/pgo/regenerate.ps1 -SkipBuild -SkipTraining -SkipMerge -PlainExe <plain.exe> -PgoExe <pgo.exe> -Pairs 6
#>
param(
    [int]$Games = 10,
    [int]$Jobs = 4,
    [int]$Pairs = 10,
    [int]$ValidateGames = 2000,
    [string]$Deck = "117D32",
    [string]$LlvmProfdata = "",
    [string]$PlainExe = "",
    [string]$PgoExe = "",
    [switch]$SkipBuild,
    [switch]$SkipTraining,
    [switch]$SkipMerge,
    [switch]$SkipValidate
)

$ErrorActionPreference = "Stop"

$EngineDir = Split-Path -Parent $PSScriptRoot
$ProfilePath = Join-Path $PSScriptRoot "merged.profdata"
$RawDir = Join-Path $env:TEMP "rabuka_pgo_raw"
$GenTarget = Join-Path $env:TEMP "rabuka_pgo_gen"
$PlainTarget = Join-Path $env:TEMP "rabuka_pgo_plain"
$PgoTarget = Join-Path $env:TEMP "rabuka_pgo_use"
$ExeName = if ($env:OS -eq "Windows_NT") { "sim_bench.exe" } else { "sim_bench" }

# Save and restore the caller's environment: RUSTFLAGS in particular must not
# leak into later builds (an identical-looking RUSTFLAGS string is what makes
# cargo reuse the wrong objects and thin-LTO fail).
$savedRustflags = $env:RUSTFLAGS
$savedTargetDir = $env:CARGO_TARGET_DIR
$savedWarmup = $env:SIM_BENCH_WARMUP_SECS
$savedProfileFile = $env:LLVM_PROFILE_FILE

function Write-Step([string]$Text) {
    Write-Host ""
    Write-Host "== $Text =="
}

function Assert-Exit([string]$What) {
    if ($LASTEXITCODE -ne 0) {
        throw "$What failed with exit code $LASTEXITCODE"
    }
}

function Find-LlvmProfdata {
    if ($LlvmProfdata -ne "") {
        if (-not (Test-Path $LlvmProfdata)) { throw "llvm-profdata not found at $LlvmProfdata" }
        return $LlvmProfdata
    }
    $cmd = Get-Command llvm-profdata -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $sysroot = (& rustc --print sysroot).Trim()
    $hostLine = (& rustc -vV | Select-String "^host:").Line
    $hostTriple = $hostLine.Substring(5).Trim()
    foreach ($leaf in @("llvm-profdata.exe", "llvm-profdata")) {
        $candidate = Join-Path $sysroot ("lib\rustlib\{0}\bin\{1}" -f $hostTriple, $leaf)
        if (Test-Path $candidate) { return $candidate }
    }
    throw "llvm-profdata not found. Install it with: rustup component add llvm-tools-preview (or pass -LlvmProfdata)"
}

try {
    Push-Location $EngineDir
    try {
        if (-not $SkipBuild) {
            Write-Step "instrumented build (-Cprofile-generate)"
            $env:RUSTFLAGS = "-Cprofile-generate=$RawDir"
            $env:CARGO_TARGET_DIR = $GenTarget
            & cargo build --release -p rabuka_bins --bin sim_bench
            Assert-Exit "instrumented build"
        }

        if (-not $SkipTraining) {
            Write-Step "corpus training run"
            New-Item -ItemType Directory -Force $RawDir | Out-Null
            Get-ChildItem $RawDir -Filter *.profraw -ErrorAction SilentlyContinue | Remove-Item
            $env:SIM_BENCH_WARMUP_SECS = "0"
            $env:LLVM_PROFILE_FILE = Join-Path $RawDir "pgo-%p.profraw"
            & (Join-Path $GenTarget ("release\" + $ExeName)) --games $Games --repeat 1 --seed 1 --policy random --jobs $Jobs
            Assert-Exit "training run"
            $env:LLVM_PROFILE_FILE = $savedProfileFile
        }

        if (-not $SkipMerge) {
            Write-Step "merge profile"
            $profdata = Find-LlvmProfdata
            $rawFiles = @(Get-ChildItem $RawDir -Filter *.profraw | ForEach-Object { $_.FullName })
            if ($rawFiles.Count -eq 0) { throw "no .profraw files in $RawDir - run the training step first" }
            & $profdata merge -o $ProfilePath @rawFiles
            Assert-Exit "llvm-profdata merge"
            Write-Host ("wrote {0} ({1:N0} bytes from {2} .profraw files)" -f $ProfilePath, (Get-Item $ProfilePath).Length, $rawFiles.Count)
        }

        if (-not $SkipValidate) {
            # Build only the arm that was not supplied: passing -PlainExe /
            # -PgoExe is how an already-built pair is re-measured without a
            # 15-minute rebuild.
            $plain = $PlainExe
            if ($plain -eq "") {
                Write-Step "plain build"
                Remove-Item Env:\RUSTFLAGS -ErrorAction SilentlyContinue
                $env:CARGO_TARGET_DIR = $PlainTarget
                & cargo build --release -p rabuka_bins --bin sim_bench
                Assert-Exit "plain build"
                $plain = Join-Path $PlainTarget ("release\" + $ExeName)
            }

            $pgo = $PgoExe
            if ($pgo -eq "") {
                Write-Step "profile-use build"
                $env:RUSTFLAGS = "-Cprofile-use=$ProfilePath"
                $env:CARGO_TARGET_DIR = $PgoTarget
                # Cargo keys artifacts by the RUSTFLAGS STRING, not by the
                # profile file's contents: after regenerating the profile at
                # the same path it would silently reuse the old binary. And a
                # PARTIAL clean is not enough - dependency objects from the
                # old profile make thin LTO fail with conflicting
                # `ProfileSummary` module flags (measured 2026-12-18), which is
                # exactly why the recipe in Cargo.toml says `cargo clean`.
                & cargo clean
                Assert-Exit "cargo clean"
                & cargo build --release -p rabuka_bins --bin sim_bench
                Assert-Exit "profile-use build"
                $pgo = Join-Path $PgoTarget ("release\" + $ExeName)
            }
            foreach ($exe in @($plain, $pgo)) {
                if (-not (Test-Path $exe)) { throw "binary not found: $exe" }
            }

            Write-Step "paired interleaved measurement ($Pairs pairs x $ValidateGames games on $Deck)"
            Remove-Item Env:\RUSTFLAGS -ErrorAction SilentlyContinue
            $env:SIM_BENCH_WARMUP_SECS = "0"
            $benchArgs = @("--deck", $Deck, "--games", "$ValidateGames", "--repeat", "1", "--jobs", "1", "--policy", "random")
            $ratios = New-Object System.Collections.ArrayList
            $actionTotals = New-Object System.Collections.ArrayList
            for ($round = 1; $round -le $Pairs; $round++) {
                $order = if ($round % 2 -eq 1) { @(@("plain", $plain), @("pgo", $pgo)) } else { @(@("pgo", $pgo), @("plain", $plain)) }
                $times = @{}
                foreach ($arm in $order) {
                    $summary = (& $arm[1] @benchArgs 2>$null | Select-String "SIM_BENCH_SUMMARY" | ForEach-Object { $_.Line })
                    if ($summary -match "total_secs=([\d.]+).*total_actions=(\d+)") {
                        $times[$arm[0]] = [double]$matches[1]
                        [void]$actionTotals.Add($matches[2])
                    } else {
                        throw "could not parse SIM_BENCH_SUMMARY from $($arm[0])"
                    }
                }
                $ratio = $times["plain"] / $times["pgo"]
                [void]$ratios.Add($ratio)
                Write-Host ("pair {0,2}: plain={1,6:N3}s pgo={2,6:N3}s plain/pgo={3,6:N3}" -f $round, $times["plain"], $times["pgo"], $ratio)
            }
            $sorted = $ratios | Sort-Object
            $mid = [int][math]::Floor($sorted.Count / 2)
            $median = if ($sorted.Count % 2 -eq 1) { $sorted[$mid] } else { ($sorted[$mid - 1] + $sorted[$mid]) / 2 }
            $wins = ($ratios | Where-Object { $_ -gt 1 }).Count
            $sameActions = (@($actionTotals | Select-Object -Unique).Count -eq 1)
            Write-Host ""
            Write-Host ("RESULT n={0} median plain/pgo={1:N3} pgo_wins={2}/{0} min={3:N3} max={4:N3} identical_actions={5}" -f $ratios.Count, $median, $wins, $sorted[0], $sorted[-1], $sameActions)
            if (-not $sameActions) {
                Write-Host "WARNING: the arms played different games - the ratio is not a valid A/B."
            }
        }
    } finally {
        Pop-Location
    }
} finally {
    # Restore exactly: assigning $null leaves an EMPTY env var behind, and an
    # empty RUSTFLAGS is not the same fingerprint as an unset one for cargo.
    foreach ($pair in @(
            @("RUSTFLAGS", $savedRustflags),
            @("CARGO_TARGET_DIR", $savedTargetDir),
            @("SIM_BENCH_WARMUP_SECS", $savedWarmup),
            @("LLVM_PROFILE_FILE", $savedProfileFile)
        )) {
        if ($null -eq $pair[1]) {
            Remove-Item ("Env:" + $pair[0]) -ErrorAction SilentlyContinue
        } else {
            Set-Item ("Env:" + $pair[0]) $pair[1]
        }
    }
}
