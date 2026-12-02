#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(dirname "$(readlink -f "$0")")"

run_checks() {
    cargo clippy --manifest-path "$SCRIPT_DIR/Cargo.toml" --all-targets -- -D warnings
    cargo test --manifest-path "$SCRIPT_DIR/Cargo.toml" "$@"
}

if command -v cargo >/dev/null 2>&1; then
    run_checks "$@"
else
    exec nix develop "$SCRIPT_DIR" --command "$0" "$@"
fi

