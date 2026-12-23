# tools/cargo_guard.sh -- refuse `cargo check` / `cargo build` in this repo.
#
# AGENTS.md: "ONLY `cargo test`. NEVER run `cargo check` or `cargo build`".
# Source this from ~/.bashrc (or a session) to get a `cargo` shell function that
# refuses the banned subcommands and delegates everything else to the real
# cargo. The PowerShell twin is tools/cargo_guard.ps1.
#
#     . tools/cargo_guard.sh

cargo() {
    case "${1:-}" in
        check|build|c|b)
            echo "cargo $1 is BANNED in this repo (AGENTS.md): compile validation comes only from 'cargo test'. Use 'cargo test --tests'." >&2
            return 1
            ;;
    esac
    command cargo "$@"
}
