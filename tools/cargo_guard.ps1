# tools/cargo_guard.ps1 -- refuse `cargo check` / `cargo build` in this repo.
#
# AGENTS.md: "ONLY `cargo test`. NEVER run `cargo check` or `cargo build` --
# ever. Compile validation comes exclusively from the test suite."
# A rule in prose is one more thing an agent can get wrong, so this defines a
# `cargo` function that refuses the banned subcommands and delegates the rest
# to the real cargo.exe.
#
# Usage (once per session, or from $PROFILE):
#     . C:\Users\...\rabuka_reloaded\tools\cargo_guard.ps1
#
# The function shadows the `cargo` command; the real executable is resolved as
# cargo.exe (an Application) so there is no recursion.

function cargo {
    $argv = @($args)
    if ($argv.Count -gt 0 -and $argv[0] -in @('check', 'build', 'c', 'b')) {
        $msg = "cargo {0} is BANNED in this repo (AGENTS.md): compile validation comes only from `cargo test`. Use `cargo test --tests`." -f $argv[0]
        Write-Error $msg
        $global:LASTEXITCODE = 1
        return 1
    }
    $real = Get-Command cargo.exe -CommandType Application -ErrorAction SilentlyContinue |
            Select-Object -First 1
    if (-not $real) {
        Write-Error "cargo_guard: cargo.exe not found on PATH"
        $global:LASTEXITCODE = 127
        return 127
    }
    & $real.Source @argv
}
