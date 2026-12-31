#!/bin/bash
# Package the retained test artifact: a signed app ZIP with reproducible QA tools.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"

if [[ "$(uname -s)" != Darwin || $# -ne 1 ]]; then
  echo 'Usage: scripts/package-macos-test.sh build/Anywhere.app (macOS only)' >&2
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
if (bundle.get('AnywhereTestPackage') or (app / 'Contents/Resources/QA').exists()):
    sys.exit('Select a freshly built app instead of an existing test package.')
PY

codesign --verify --deep --strict "$APP"
if codesign -dr - "$APP" 2>&1 | grep -q 'designated => cdhash'; then
  echo 'Use the persistent signing identity before packaging.' >&2
  exit 1
fi

SIGN_IDENTITY="${ANYWHERE_CODESIGN_IDENTITY:-Anywhere Local Code Signing}"
if ! security find-identity -p codesigning | grep -Fq "$SIGN_IDENTITY"; then
  echo "Code signing identity '$SIGN_IDENTITY' was not found." >&2
  exit 1
fi

ARCH="$(lipo -archs "$APP/Contents/MacOS/Anywhere")"
if [[ "$ARCH" == *' '* ]]; then
  ARCH=universal
fi
TEST_APP_NAME=Anywhere-test.app
ZIP_NAME="Anywhere-test-macos-$ARCH.zip"
OUTPUT_APP="$ROOT/build/$TEST_APP_NAME"
OUTPUT_DSYM="$ROOT/build/$TEST_APP_NAME.dSYM"
OUTPUT_ZIP="$ROOT/build/$ZIP_NAME"

SCRATCH="$(mktemp -d "$ROOT/build/.package-test.XXXXXX")"
trap 'rm -rf "$SCRATCH"' EXIT
TEST_APP="$SCRATCH/$TEST_APP_NAME"
ditto "$APP" "$TEST_APP"
QA="$TEST_APP/Contents/Resources/QA"
mkdir -p "$QA/desktop-acceptance" "$SCRATCH/tools" "$TEST_APP/Contents/Helpers"
cargo build --manifest-path scripts/macos-tools/Cargo.toml --target-dir scripts/macos-tools/target \
  --locked --release --bin mac-desktop
cp scripts/macos-tools/target/release/mac-desktop "$TEST_APP/Contents/Helpers/"
codesign --force --sign "$SIGN_IDENTITY" "$TEST_APP/Contents/Helpers/mac-desktop"
for required in \
  "$ROOT/scripts/desktop-acceptance/run.py" \
  "$ROOT/scripts/test-package/README.md" \
  "$ROOT/scripts/test-package/fixtures.py" \
  "$ROOT/scripts/test-package/self_test.py" \
  "$ROOT/scripts/test-package/run-app.sh"; do
  if [[ ! -f "$required" ]]; then
    echo "Missing test-package source: $required" >&2
    exit 1
  fi
done
cp "$ROOT/scripts/desktop-acceptance/run.py" \
  "$QA/desktop-acceptance/"
cp "$ROOT/scripts/test-package/README.md" \
  "$ROOT/scripts/test-package/fixtures.py" \
  "$ROOT/scripts/test-package/self_test.py" \
  "$ROOT/scripts/test-package/run-app.sh" \
  "$QA/"
chmod +x "$QA/fixtures.py" "$QA/self_test.py" "$QA/run-app.sh"

TOOLS=(
  application_history_measure
  clipboard_history_measure
  file_result_memory
  file_search_measure
  hot_path_measure
  measure
  memory_measure
  web_sdk_conformance
  projection_measure
  task_detail_measure
  inspect_web_package
  platform
)
cargo build --locked --release \
  -p anywhere-core \
  -p anywhere-gpui \
  -p anywhere-plugin \
  -p anywhere-platform \
  --examples
for tool in "${TOOLS[@]}"; do
  SOURCE="$ROOT/target/release/examples/$tool"
  if [[ ! -x "$SOURCE" ]]; then
    echo "Expected test tool was not built: $tool" >&2
    exit 1
  fi
  cp "$SOURCE" "$SCRATCH/tools/$tool"
done
(
  cd "$SCRATCH/tools"
  /usr/bin/zip -qry "$QA/tools.zip" .
)

SDK_DIR="${ANYWHERE_TEST_PLUGIN_SDK_DIR:-$ROOT/build/plugin-sdk}"
shopt -s nullglob
sdk_archives=("$SDK_DIR"/anywhere-sdk-*.tgz)
if [[ ${#sdk_archives[@]} -ne 1 ]]; then
  echo "Expected one anywhere-sdk-*.tgz in $SDK_DIR." >&2
  echo 'Run scripts/package-plugin-sdk.sh or set ANYWHERE_TEST_PLUGIN_SDK_DIR.' >&2
  exit 1
fi
SDK_ARCHIVE="${sdk_archives[0]}"
cp "$SDK_ARCHIVE" "$QA/"
if [[ -f "$SDK_ARCHIVE.sha256" ]]; then
  cp "$SDK_ARCHIVE.sha256" "$QA/"
fi

for key in AnywhereBuildChannel AnywhereTestPackage AnywhereTestManifest; do
  /usr/libexec/PlistBuddy -c "Delete :$key" "$TEST_APP/Contents/Info.plist" >/dev/null 2>&1 || true
done
/usr/libexec/PlistBuddy \
  -c 'Add :AnywhereBuildChannel string test' \
  -c 'Add :AnywhereTestPackage bool true' \
  -c 'Add :AnywhereTestManifest string QA/manifest.json' \
  "$TEST_APP/Contents/Info.plist"

sign_options=(--force --sign "$SIGN_IDENTITY" --entitlements "$ROOT/crates/anywhere-gpui/macos/Release.entitlements")
if [[ "${ANYWHERE_MACOS_DISTRIBUTION:-}" == developer-id ]]; then
  sign_options+=(--options runtime --timestamp)
fi
python3 - "$APP" "$QA" "$SDK_ARCHIVE" "${TOOLS[@]}" <<'PY'
import datetime
import hashlib
import json
import pathlib
import plistlib
import subprocess
import sys

app = pathlib.Path(sys.argv[1])
qa = pathlib.Path(sys.argv[2])
sdk = pathlib.Path(sys.argv[3])
included_tools = sys.argv[4:]
info = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
executable = app / 'Contents/MacOS/Anywhere'


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


commit = subprocess.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip()
dirty = bool(subprocess.check_output(
    ['git', 'status', '--porcelain=v1', '--untracked-files=normal'],
    text=True,
).strip())
manifest = {
    'schema': 1,
    'channel': 'test',
    'platform': 'macos',
    'version': info['CFBundleShortVersionString'],
    'build': info['CFBundleVersion'],
    'architecture': subprocess.check_output(
        ['lipo', '-archs', executable], text=True
    ).strip(),
    'commit': commit,
    'source_dirty': dirty,
    'generated_at': datetime.datetime.now(datetime.timezone.utc)
        .replace(microsecond=0)
        .isoformat(),
    'source_executable_sha256': sha256(executable),
    'tools_sha256': sha256(qa / 'tools.zip'),
    'plugin_sdk': {
        'name': sdk.name,
        'sha256': sha256(sdk),
    },
    'features': [
        'desktop-acceptance',
        'deterministic-fixtures',
        'isolated-data-launcher',
        'measurement-tools',
        'plugin-sdk',
        'source-provenance',
    ],
    'tools': included_tools,
}
(qa / 'manifest.json').write_text(
    json.dumps(manifest, ensure_ascii=False, indent=2) + '\n',
    encoding='utf-8',
)
PY

codesign "${sign_options[@]}" "$TEST_APP"
codesign --verify --deep --strict "$TEST_APP"
python3 "$QA/self_test.py" >/dev/null

ditto -c -k --sequesterRsrc --keepParent "$TEST_APP" "$SCRATCH/$ZIP_NAME"
rm -rf "$OUTPUT_APP" "$OUTPUT_DSYM"
ditto "$TEST_APP" "$OUTPUT_APP"
if [[ -d "$APP.dSYM" ]]; then
  ditto "$APP.dSYM" "$OUTPUT_DSYM"
fi
mv -f "$SCRATCH/$ZIP_NAME" "$OUTPUT_ZIP"
(
  cd "$ROOT/build"
  shasum -a 256 "$ZIP_NAME" >"$ZIP_NAME.sha256"
)

printf 'Test app: %s\n' "$OUTPUT_APP"
printf 'Test ZIP: %s\n' "$OUTPUT_ZIP"
printf 'Checksum: %s\n' "$OUTPUT_ZIP.sha256"
