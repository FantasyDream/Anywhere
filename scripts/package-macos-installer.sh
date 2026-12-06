#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"

if [[ "$(uname -s)" != Darwin || $# -ne 1 ]]; then
  echo 'Usage: scripts/package-macos-installer.sh build/Anywhere.app (macOS only)' >&2
  exit 2
fi

APP="$(python3 scripts/macos_app_path.py "$1")"
SOURCE_INFO="$ROOT/crates/anywhere-gpui/macos/Info.plist"
python3 - "$APP" "$SOURCE_INFO" <<'PY'
import pathlib
import plistlib
import sys

app = pathlib.Path(sys.argv[1])
source_path = pathlib.Path(sys.argv[2])
if not app.is_dir():
    sys.exit('The selected app does not exist.')
source = plistlib.loads(source_path.read_bytes())
bundle_path = app / 'Contents/Info.plist'
if not bundle_path.is_file():
    sys.exit('The selected app has no Info.plist.')
bundle = plistlib.loads(bundle_path.read_bytes())
for key in ['CFBundleIdentifier', 'CFBundleShortVersionString']:
    if bundle.get(key) != source.get(key):
        sys.exit(f'The selected app has a stale {key}; rebuild it before packaging.')
PY

codesign --verify --deep --strict "$APP"
if codesign -dr - "$APP" 2>&1 | grep -q 'designated => cdhash'; then
  echo 'Use the persistent signing identity before packaging.' >&2
  exit 1
fi

EXECUTABLE="$APP/Contents/MacOS/Anywhere"
ARCH="$(lipo -archs "$EXECUTABLE")"
if [[ "$ARCH" == *' '* ]]; then
  ARCH=universal
fi

BUNDLE_ID="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP/Contents/Info.plist")"
VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP/Contents/Info.plist")"
BUILD="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$APP/Contents/Info.plist")"
PKG="$ROOT/build/Anywhere-macos-$ARCH.pkg"
DMG="$ROOT/build/Anywhere-macos-$ARCH.dmg"

SCRATCH="$(mktemp -d "$ROOT/build/.package-installer.XXXXXX")"
MOUNTED=""
cleanup() {
  if [[ -n "$MOUNTED" ]]; then
    hdiutil detach "$MOUNTED" -quiet || true
  fi
  rm -rf "$SCRATCH"
}
trap cleanup EXIT

mkdir -p "$SCRATCH/pkg-root" "$SCRATCH/dmg-root" "$SCRATCH/mount"
ditto "$APP" "$SCRATCH/pkg-root/Anywhere.app"
pkgbuild \
  --root "$SCRATCH/pkg-root" \
  --identifier "$BUNDLE_ID" \
  --version "$VERSION" \
  --install-location /Applications \
  --ownership recommended \
  "$SCRATCH/Anywhere.pkg"

if [[ -n "${ANYWHERE_INSTALLER_SIGN_IDENTITY:-}" ]]; then
  if ! security find-identity -p basic | grep -Fq "$ANYWHERE_INSTALLER_SIGN_IDENTITY"; then
    echo "Installer signing identity '$ANYWHERE_INSTALLER_SIGN_IDENTITY' was not found." >&2
    exit 1
  fi
  productsign \
    --sign "$ANYWHERE_INSTALLER_SIGN_IDENTITY" \
    "$SCRATCH/Anywhere.pkg" \
    "$SCRATCH/Anywhere-signed.pkg"
  mv "$SCRATCH/Anywhere-signed.pkg" "$SCRATCH/Anywhere.pkg"
  pkgutil --check-signature "$SCRATCH/Anywhere.pkg"
fi

pkgutil --expand "$SCRATCH/Anywhere.pkg" "$SCRATCH/expanded"
python3 - "$SCRATCH/expanded/PackageInfo" "$BUNDLE_ID" "$VERSION" <<'PY'
import sys
import xml.etree.ElementTree as ElementTree

root = ElementTree.parse(sys.argv[1]).getroot()
if root.tag != 'pkg-info':
    sys.exit('The generated installer has no package metadata.')
if root.get('identifier') != sys.argv[2] or root.get('version') != sys.argv[3]:
    sys.exit('The generated installer metadata does not match the app.')
if root.get('install-location') != '/Applications':
    sys.exit('The generated installer has the wrong install location.')
PY
pkgutil --payload-files "$SCRATCH/Anywhere.pkg" |
  grep -Fxq './Anywhere.app/Contents/MacOS/Anywhere'

ditto "$APP" "$SCRATCH/dmg-root/Anywhere.app"
ln -s /Applications "$SCRATCH/dmg-root/Applications"
hdiutil create \
  -quiet \
  -fs HFS+ \
  -format UDZO \
  -imagekey zlib-level=9 \
  -volname Anywhere \
  -srcfolder "$SCRATCH/dmg-root" \
  "$SCRATCH/Anywhere.dmg"
hdiutil verify "$SCRATCH/Anywhere.dmg" >/dev/null

if [[ -n "${ANYWHERE_CODESIGN_IDENTITY:-Anywhere Local Code Signing}" ]] &&
  security find-identity -p codesigning |
  grep -Fq "${ANYWHERE_CODESIGN_IDENTITY:-Anywhere Local Code Signing}"; then
  codesign \
    --force \
    --sign "${ANYWHERE_CODESIGN_IDENTITY:-Anywhere Local Code Signing}" \
    "$SCRATCH/Anywhere.dmg"
  codesign --verify --strict "$SCRATCH/Anywhere.dmg"
fi

hdiutil attach \
  -readonly \
  -nobrowse \
  -mountpoint "$SCRATCH/mount" \
  "$SCRATCH/Anywhere.dmg" >/dev/null
MOUNTED="$SCRATCH/mount"
codesign --verify --deep --strict "$MOUNTED/Anywhere.app"
test -L "$MOUNTED/Applications"
hdiutil detach "$MOUNTED" -quiet
MOUNTED=""

mv -f "$SCRATCH/Anywhere.pkg" "$PKG"
mv -f "$SCRATCH/Anywhere.dmg" "$DMG"
(
  cd "$ROOT/build"
  shasum -a 256 "$(basename "$PKG")" >"$(basename "$PKG").sha256"
  shasum -a 256 "$(basename "$DMG")" >"$(basename "$DMG").sha256"
)

printf 'App: %s (%s+%s)\n' "$APP" "$VERSION" "$BUILD"
printf 'Installer: %s\n' "$PKG"
printf 'Disk image: %s\n' "$DMG"
