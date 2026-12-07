#!/bin/bash
set -euo pipefail
QA="$(cd "$(dirname "$0")" && pwd)"
APP="$(cd "$QA/../../.." && pwd)"
PREVIEW=0
if [[ "${1:-}" == "--preview" ]]; then
  PREVIEW=1
  shift
fi
if [[ $# -ne 0 ]]; then
  echo 'Usage: run-app.sh [--preview]' >&2
  exit 2
fi

TEST_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/anywhere-test.XXXXXX")"
mkdir -p "$TEST_ROOT/data" "$TEST_ROOT/plugins" "$TEST_ROOT/fixtures" "$TEST_ROOT/logs"
python3 "$QA/fixtures.py" "$TEST_ROOT/fixtures" --count 32 >/dev/null

environment=(/usr/bin/env)
while IFS= read -r name; do
  case "$name" in
    ANYWHERE_* | DYLD_*) environment+=(-u "$name") ;;
  esac
done < <(compgen -e)
environment+=(
  "ANYWHERE_DATA_DIR=$TEST_ROOT/data"
  "ANYWHERE_PLUGIN_DIR=$TEST_ROOT/plugins"
  "RUST_LOG=${RUST_LOG:-anywhere_gpui=debug,anywhere_core=info}"
)
if [[ "$PREVIEW" == 1 ]]; then
  environment+=("ANYWHERE_PREVIEW=1")
fi

printf 'Test root: %s\n' "$TEST_ROOT"
printf 'Logs: %s\n' "$TEST_ROOT/logs"
exec "${environment[@]}" \
  "$APP/Contents/MacOS/Anywhere" 2>"$TEST_ROOT/logs/background.log"
