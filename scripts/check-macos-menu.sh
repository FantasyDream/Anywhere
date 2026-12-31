#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -s)" == "Darwin" ]] || exit 0
cargo test --locked -p anywhere-platform --lib macos::
tools=scripts/macos-tools/Cargo.toml
cargo fmt --manifest-path "$tools" --all -- --check
cargo test --manifest-path "$tools" --locked
cargo clippy --manifest-path "$tools" --locked --all-targets -- -D warnings
