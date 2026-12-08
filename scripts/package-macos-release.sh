#!/bin/bash
# Package production or explicitly selected development-preview installers.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"

CHANNEL=release
if [[ $# -eq 2 && "$2" == --development-preview ]]; then
  CHANNEL=preview
elif [[ $# -ne 1 ]]; then
  echo 'Usage: scripts/package-macos-release.sh build/Anywhere.app [--development-preview]' >&2
  exit 2
fi
if [[ "$(uname -s)" != Darwin ]]; then
  echo 'macOS packaging requires macOS.' >&2
  exit 2
fi

APP="$(python3 scripts/macos_app_path.py "$1")"
SOURCE_INFO="$ROOT/crates/anywhere-gpui/macos/Info.plist"
python3 - "$APP" "$SOURCE_INFO" <<'PY'
import pathlib
import plistlib
import sys

app = pathlib.Path(sys.argv[1])
source = plistlib.loads(pathlib.Path(sys.argv[2]).read_bytes())
bundle_path = app / 'Contents/Info.plist'
if not app.is_dir() or not bundle_path.is_file():
    sys.exit('The selected app does not exist or has no Info.plist.')
bundle = plistlib.loads(bundle_path.read_bytes())
for key in ['CFBundleIdentifier', 'CFBundleShortVersionString']:
    if bundle.get(key) != source.get(key):
        sys.exit(f'The selected app has a stale {key}; rebuild it before packaging.')
if (bundle.get('AnywhereBuildChannel') == 'test'
        or bundle.get('AnywhereTestPackage')
        or (app / 'Contents/Resources/QA').exists()):
    sys.exit('Formal installers cannot contain a test app or QA resources.')
PY

codesign --verify --deep --strict "$APP"
signature="$(codesign -dv --verbose=4 "$APP" 2>&1)"
if [[ "$CHANNEL" == preview ]]; then
  if codesign -dr - "$APP" 2>&1 | grep -q 'designated => cdhash'; then
    echo 'Preview installers require a persistent development signing identity.' >&2
    exit 1
  fi
  ANYWHERE_CODESIGN_IDENTITY="${ANYWHERE_CODESIGN_IDENTITY:-Anywhere Local Code Signing}"
  if ! security find-identity -p codesigning | grep -Fq "$ANYWHERE_CODESIGN_IDENTITY"; then
    echo 'The development code signing identity was not found.' >&2
    exit 1
  fi
else
  if ! grep -q '^Authority=Developer ID Application: ' <<<"$signature"; then
    echo 'Formal packages require a Developer ID Application signed app.' >&2
    exit 1
  fi
  if ! grep -Eq '^CodeDirectory .*flags=0x[0-9a-f]+\([^)]*runtime' <<<"$signature" ||
    ! grep -q '^Timestamp=' <<<"$signature"; then
    echo 'Formal packages require Hardened Runtime and a secure timestamp.' >&2
    exit 1
  fi

  : "${ANYWHERE_INSTALLER_SIGN_IDENTITY:?Configure the Developer ID Installer identity}"
  : "${ANYWHERE_CODESIGN_IDENTITY:?Configure the Developer ID Application identity}"
  if ! security find-identity -p basic | grep -Fq "$ANYWHERE_INSTALLER_SIGN_IDENTITY"; then
    echo "Installer signing identity '$ANYWHERE_INSTALLER_SIGN_IDENTITY' was not found." >&2
    exit 1
  fi
fi

EXECUTABLE="$APP/Contents/MacOS/Anywhere"
ARCH="$(lipo -archs "$EXECUTABLE")"
if [[ "$ARCH" == *' '* ]]; then
  ARCH=universal
fi
BUNDLE_ID="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP/Contents/Info.plist")"
VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP/Contents/Info.plist")"
BUILD="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$APP/Contents/Info.plist")"
PREFIX=Anywhere-macos
if [[ "$CHANNEL" == preview ]]; then PREFIX=Anywhere-preview-macos; fi
PKG="$ROOT/build/$PREFIX-$ARCH.pkg"
DMG="$ROOT/build/$PREFIX-$ARCH.dmg"

SCRATCH="$(mktemp -d "$ROOT/build/.package-release.XXXXXX")"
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
  --component-plist "$ROOT/crates/anywhere-gpui/macos/InstallerComponents.plist" \
  --identifier "$BUNDLE_ID" \
  --version "$VERSION" \
  --install-location /Applications \
  --ownership recommended \
  "$SCRATCH/unsigned.pkg"
if [[ "$CHANNEL" == release ]]; then
  productsign \
    --sign "$ANYWHERE_INSTALLER_SIGN_IDENTITY" \
    "$SCRATCH/unsigned.pkg" \
    "$SCRATCH/Anywhere.pkg"
  signature="$(pkgutil --check-signature "$SCRATCH/Anywhere.pkg")"
  grep -q 'Developer ID Installer' <<<"$signature"
else
  mv "$SCRATCH/unsigned.pkg" "$SCRATCH/Anywhere.pkg"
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
sign_options=(--force --sign "$ANYWHERE_CODESIGN_IDENTITY")
if [[ "$CHANNEL" == release ]]; then sign_options+=(--timestamp); fi
codesign "${sign_options[@]}" "$SCRATCH/Anywhere.dmg"
codesign --verify --strict "$SCRATCH/Anywhere.dmg"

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
if [[ "$CHANNEL" == preview ]]; then
  echo 'Development preview: unsigned PKG; development-signed app and DMG; not notarized.'
fi
