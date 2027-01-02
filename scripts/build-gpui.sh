#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"

if [[ "$(uname -s)" != Darwin ]]; then
  echo 'Anywhere builds on macOS only.' >&2
  exit 1
fi

APP="$(python3 scripts/macos_app_path.py \
  "${ANYWHERE_OUTPUT:-$ROOT/build/Anywhere.app}")"
VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)"
BUILD="${ANYWHERE_BUILD:-1}"
SIGN_IDENTITY="${ANYWHERE_CODESIGN_IDENTITY:-Anywhere Local Code Signing}"

python3 scripts/generate-design-tokens.py --check
python3 scripts/generate-gpui-localizations.py --check
python3 -m unittest discover -s scripts/tests -p test_gpui_localizations.py
plutil -lint crates/anywhere-gpui/macos/Info.plist crates/anywhere-gpui/macos/Release.entitlements

cargo build --locked --release -p anywhere-gpui
python3 scripts/check_fonts.py target/release/anywhere-gpui

rm -rf "$APP"
mkdir -p \
  "$APP/Contents/MacOS" \
  "$APP/Contents/Resources/Licenses"
cp target/release/anywhere-gpui "$APP/Contents/MacOS/Anywhere"
if otool -L "$APP/Contents/MacOS/Anywhere" | grep -qiE 'WebKit|QuickLook'; then
  echo 'Unexpected WebKit or QuickLook linkage in pure-GPUI build.' >&2
  exit 1
fi
DSYM_SOURCE="target/release/anywhere-gpui.dSYM"
DSYM_DEST="$APP.dSYM"
rm -rf "$DSYM_DEST"
if [[ -d "$DSYM_SOURCE" ]]; then
  ditto "$DSYM_SOURCE" "$DSYM_DEST"
fi
cp crates/anywhere-gpui/macos/Info.plist "$APP/Contents/Info.plist"
cp resources/icon/Anywhere.icns "$APP/Contents/Resources/Anywhere.icns"
ditto resources/native-localizations "$APP/Contents/Resources"
cp LICENSE "$APP/Contents/Resources/Licenses/Anywhere.txt"

/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" \
  "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $BUILD" \
  "$APP/Contents/Info.plist"

if [[ "$SIGN_IDENTITY" == "-" ]] ||
  ! security find-identity -p codesigning | grep -Fq "$SIGN_IDENTITY"; then
  echo "Code signing identity '$SIGN_IDENTITY' was not found." >&2
  echo 'Run scripts/setup-local-signing.sh or set ANYWHERE_CODESIGN_IDENTITY.' >&2
  exit 1
fi

sign_options=(--force --sign "$SIGN_IDENTITY" --entitlements crates/anywhere-gpui/macos/Release.entitlements)
if [[ "${ANYWHERE_MACOS_DISTRIBUTION:-}" == developer-id ]]; then
  sign_options+=(--options runtime --timestamp)
fi
codesign "${sign_options[@]}" "$APP"
codesign --verify --deep --strict "$APP"
plutil -lint "$APP/Contents/Info.plist"

printf 'Built %s (%s+%s)\n' "$APP" "$VERSION" "$BUILD"
