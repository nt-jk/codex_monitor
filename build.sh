#!/usr/bin/env bash
set -eu

usage() {
    cat <<'EOF'
Usage: build.sh [full | clean | --help]
  (none)  Build release in parallel using the CPU count and Cargo.lock.
          macOS also builds the desktop command and Codex Monitor.app.
  full    Run cargo clean, preserve data/logs, then build release (requires Python 3).
  clean   Clean only this app's release artifacts; keep dependencies.
  --help  Show this help.
EOF
}

if (( $# > 1 )); then
    usage >&2
    exit 2
fi

mode=${1-}
case "$mode" in
    --help) usage; exit 0 ;;
    ''|full|clean) ;;
    *) usage >&2; exit 2 ;;
esac

cd -- "$(dirname -- "${BASH_SOURCE[0]}")"

if ! command -v cargo >/dev/null; then
    cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
    export PATH="$cargo_bin:$PATH"
fi

case "$mode" in
    clean)
        if [[ $(uname -s) == Darwin ]]; then bash scripts/package_macos.sh clean; fi
        exec cargo clean -p codex-session-probe --release --locked ;;
    full) python3 scripts/clean_full.py ;;
esac

jobs=$(nproc 2>/dev/null || getconf _NPROCESSORS_ONLN 2>/dev/null || printf '%s\n' 8)
printf 'Building release with %s parallel jobs...\n' "$jobs"
if [[ $(uname -s) == Darwin ]]; then
    cargo build --release --features desktop --locked -j "$jobs"
    exec bash scripts/package_macos.sh
fi
exec cargo build --release --locked -j "$jobs"
