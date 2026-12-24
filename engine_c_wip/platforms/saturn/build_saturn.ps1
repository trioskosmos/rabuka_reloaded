# Rabuka Reloaded - Sega Saturn build (C engine + Jo Engine)
#
#   engine_c_wip (C) -> sh-elf-gcc (Jo Engine) -> game.cue/.bin -> Ymir
#
# Requirements:
#   - a Jo Engine checkout (it bundles the sh-elf GCC toolchain):
#       git clone --depth 1 https://github.com/johannes-fetz/joengine.git
#   - a Saturn IPL ROM and a 32 Mbit DRAM cartridge for the emulator
#     (the card/ability data lives in cartridge RAM, see the README)
#
# Environment overrides:
#   JO_ENGINE_DIR   Jo Engine checkout (default: the temp clone below)

$ErrorActionPreference = "Stop"

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$engine = Resolve-Path (Join-Path $here "..\..")
$jo = $env:JO_ENGINE_DIR
if (-not $jo) { $jo = "C:\Users\trios\AppData\Local\Temp\opencode\saturn\joengine" }
$project = Join-Path $jo "Projects\rabuka_saturn_c"
$out = Join-Path $here "output"

if (-not (Test-Path (Join-Path $jo "Compiler\WINDOWS\bin\sh-elf-gcc.exe"))) {
    Write-Host "Jo Engine not found at $jo (set JO_ENGINE_DIR)."
    exit 1
}

Write-Host "=== [1/3] sync sources into $project ==="
# Subsetted Japanese font from tools/font/used_chars.py (shared with 3DS/GBA).
py -3 (Join-Path $here "build_saturn_font.py")
if ($LASTEXITCODE -ne 0) { Write-Host "font generation failed"; exit 1 }
if (Test-Path (Join-Path $project "src")) { Remove-Item (Join-Path $project "src") -Recurse -Force }
if (Test-Path (Join-Path $project "include")) { Remove-Item (Join-Path $project "include") -Recurse -Force }
New-Item -ItemType Directory -Force -Path $project, (Join-Path $project "cd"), $out | Out-Null
Copy-Item (Join-Path $engine "src") $project -Recurse -Force
Copy-Item (Join-Path $engine "include") $project -Recurse -Force
Copy-Item (Join-Path $engine "src\cards.bin") (Join-Path $project "cd\CARDS.BIN") -Force
Copy-Item (Join-Path $engine "src\abilities_strings.bin") (Join-Path $project "cd\ABSTR.BIN") -Force
Copy-Item (Join-Path $here "cd\FONT.BIN") (Join-Path $project "cd\FONT.BIN") -Force
Copy-Item (Join-Path $here "makefile"), (Join-Path $here "compile.bat"),
          (Join-Path $here "saturn_main.c"), (Join-Path $here "saturn_font.c"),
          (Join-Path $here "saturn_font.h"), (Join-Path $here "saturn_font_gen.h") $project -Force
py -3 (Join-Path $here "gen_saturn_decks.py") --limit 8 (Join-Path $project "saturn_decks.h")
if ($LASTEXITCODE -ne 0) { Write-Host "deck generation failed"; exit 1 }

Write-Host "=== [2/3] sh-elf-gcc + Jo Engine ==="
$log = Join-Path $out "make.log"
$errLog = Join-Path $out "make.err.log"
# Run via cmd.exe with ONE single-quoted command string so cmd (not PowerShell or
# Start-Process) owns the file redirections. Start-Process throws on hosts that
# carry both HTTPS_PROXY and https_proxy env keys, and PS native `2>&1` mangles lines.
Push-Location $project
try {
    & cmd.exe /c "compile.bat 1>`"$log`" 2>`"$errLog`""
    $makeExit = $LASTEXITCODE
} finally {
    Pop-Location
}
if ($makeExit -ne 0) {
    Write-Host "BUILD FAILED ($makeExit); full log: $log"
    Get-Content $log -Tail 30
    Get-Content $errLog -Tail 30
    exit 1
}

Write-Host "=== [3/3] disc image ==="
Copy-Item (Join-Path $project "game.iso"), (Join-Path $project "game.cue"),
          (Join-Path $project "game.bin"), (Join-Path $project "game.elf") $out -Force
Get-ChildItem $out -Include game.iso, game.cue, game.bin, game.elf -File |
    Select-Object Name, Length
Write-Host "DONE: load $out\game.cue in Ymir (DRAM cartridge + IPL ROM)"
