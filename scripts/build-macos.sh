#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
APP="$(python3 scripts/macos_app_path.py "${ANYWHERE_APP_OUTPUT:-$ROOT/build/Anywhere.app}")"
ANYWHERE_OUTPUT="$APP" \
  ANYWHERE_BUILD="${ANYWHERE_BUILD:-$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' crates/anywhere-gpui/macos/Info.plist)}" \
  scripts/build-gpui.sh
# Only register with LaunchServices when installing to /Applications or when explicitly requested,
# avoiding duplicate LaunchServices entries for build/Anywhere.app alongside /Applications/Anywhere.app.
LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
if [[ -x "$LSREGISTER" && ("$APP" == /Applications/*.app || "${ANYWHERE_REGISTER_LS:-0}" == "1") ]]; then
  "$LSREGISTER" -f "$APP"
fi
printf 'Built %s\n' "$APP"
