<#
.SYNOPSIS
    Run a native command and capture stdout/stderr to files without truncation.

.DESCRIPTION
    Mechanises the AGENTS.md rule: `2>&1 | Out-File` CORRUPTS native output --
    PowerShell turns stderr into error records and re-emits them at console
    width, hard-truncating every line -- so a long run must be captured with
    Start-Process redirection and then READ FROM THE FILE (with the Read tool,
    or Get-Content -Raw).

    This wrapper does exactly that and returns the command's exit code.
    Start-Process cannot merge the two streams into one file without a shell,
    so stdout and stderr go to separate files:
        <Out>.out   stdout
        <Out>.err   stderr

    Caveat (shared with the raw recipe): ArgumentList is re-joined with spaces,
    so an argument that itself contains spaces must be quoted the way the
    target command expects, or passed from a file/response file.

.EXAMPLE
    tools/capture.ps1 -Out $env:TEMP\rb_gate -- bash tools/run_all_parallel.sh 6
    Get-Content $env:TEMP\rb_gate.out -Tail 20

.EXAMPLE
    tools/capture.ps1 -Out C:\tmp\soak -- engine_c_wip\rb_engine_t_match_soak.exe
#>
param(
    [Parameter(Mandatory = $true)][string]$Out,
    [Parameter(ValueFromRemainingArguments = $true)][string[]]$Command
)
if (-not $Command -or $Command.Count -eq 0) {
    Write-Error "capture: no command (usage: capture.ps1 -Out BASE -- PROGRAM [ARGS...])"
    exit 2
}
if ($Command[0] -eq '--') {
    if ($Command.Count -le 1) {
        Write-Error "capture: nothing after --"
        exit 2
    }
    $Command = $Command[1..($Command.Count - 1)]
}
$exe = $Command[0]
$argList = @()
if ($Command.Count -gt 1) { $argList = $Command[1..($Command.Count - 1)] }
$outFile = "$Out.out"
$errFile = "$Out.err"
$p = Start-Process -FilePath $exe -ArgumentList $argList -NoNewWindow -Wait -PassThru `
        -RedirectStandardOutput $outFile -RedirectStandardError $errFile
Write-Host "capture: exit=$($p.ExitCode) stdout=$outFile stderr=$errFile"
exit $p.ExitCode
