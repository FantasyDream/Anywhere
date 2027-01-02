#!/bin/bash
# Build, sign, install /Applications/Anywhere.app, and keep a single LaunchServices registration.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"

if [[ "$(uname -s)" != Darwin ]]; then
  echo 'Anywhere installs on macOS only.' >&2
  exit 1
fi

DEST="${ANYWHERE_INSTALL_PATH:-/Applications/Anywhere.app}"
LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"

scripts/build-macos.sh

# Quit any running Anywhere instance before replacing the installed bundle.
pkill -x Anywhere >/dev/null 2>&1 || true
sleep 0.5

rm -rf "$DEST"
ditto "$ROOT/build/Anywhere.app" "$DEST"
codesign --verify --deep --strict "$DEST"

if [[ -x "$LSREGISTER" ]]; then
  for stale in "$ROOT/build/Anywhere.app" "$ROOT/build/Anywhere-test.app"; do
    if [[ -e "$stale" ]]; then
      "$LSREGISTER" -u "$stale" >/dev/null 2>&1 || true
    fi
  done
  "$LSREGISTER" -f "$DEST"
fi

printf 'Installed %s\n' "$DEST"
