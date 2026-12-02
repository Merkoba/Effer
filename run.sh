#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(dirname "$(readlink -f "$0")")"

if command -v cargo >/dev/null 2>&1; then
    exec cargo run --manifest-path "$SCRIPT_DIR/Cargo.toml" -- "$@"
else
    exec nix develop "$SCRIPT_DIR" --command cargo run --manifest-path "$SCRIPT_DIR/Cargo.toml" -- "$@"
fi
