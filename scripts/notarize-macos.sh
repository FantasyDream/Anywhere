#!/bin/bash
# Notarize and staple one signed macOS app, PKG or DMG.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "$(uname -s)" != Darwin || $# -ne 2 ]]; then
  echo 'Usage: scripts/notarize-macos.sh APP|PKG|DMG output.json' >&2
  exit 2
fi
artifact="$(
  python3 - "$1" <<'PY'
import pathlib
import sys

print(pathlib.Path(sys.argv[1]).resolve(strict=True))
PY
)"
: "${ANYWHERE_NOTARY_KEY:?Configure the base64 App Store Connect team API key}"
: "${ANYWHERE_NOTARY_KEY_ID:?Configure the App Store Connect API key ID}"
: "${ANYWHERE_NOTARY_ISSUER:?Configure the App Store Connect issuer ID}"

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
umask 077
python3 - "$scratch/auth-key.p8" <<'PY'
import base64
import os
from pathlib import Path
import sys

Path(sys.argv[1]).write_bytes(
    base64.b64decode(os.environ['ANYWHERE_NOTARY_KEY'], validate=True)
)
PY

case "$artifact" in
  *.app)
    codesign --verify --deep --strict "$artifact"
    signature=$(codesign -dv --verbose=4 "$artifact" 2>&1)
    grep -q '^Authority=Developer ID Application: ' <<<"$signature"
    grep -Eq '^CodeDirectory .*flags=0x[0-9a-f]+\([^)]*runtime' <<<"$signature"
    grep -q '^Timestamp=' <<<"$signature"
    submission="$scratch/submission.zip"
    assessment=(--type execute)
    ditto -c -k --sequesterRsrc --keepParent "$artifact" "$submission"
    ;;
  *.pkg)
    signature=$(pkgutil --check-signature "$artifact")
    grep -q 'Developer ID Installer' <<<"$signature"
    submission="$artifact"
    assessment=(--type install)
    ;;
  *.dmg)
    codesign --verify --strict "$artifact"
    signature=$(codesign -dv --verbose=4 "$artifact" 2>&1)
    grep -q '^Authority=Developer ID Application: ' <<<"$signature"
    grep -q '^Timestamp=' <<<"$signature"
    submission="$artifact"
    assessment=(--type open --context context:primary-signature)
    ;;
  *)
    echo 'Notarization supports .app bundles, .pkg installers and .dmg images.' >&2
    exit 2
    ;;
esac

credentials=(--key "$scratch/auth-key.p8" --key-id "$ANYWHERE_NOTARY_KEY_ID" --issuer "$ANYWHERE_NOTARY_ISSUER")
xcrun notarytool submit "$submission" "${credentials[@]}" \
  --wait --timeout 30m --output-format json >"$scratch/submission.json"
cat "$scratch/submission.json"
if ! jq -e '.status == "Accepted" and (.id | type == "string" and length > 0)' \
  "$scratch/submission.json" >/dev/null; then
  submission_id=$(jq -r '.id // empty' "$scratch/submission.json")
  if [[ -n "$submission_id" ]]; then
    xcrun notarytool log "$submission_id" "${credentials[@]}"
  fi
  exit 1
fi
xcrun stapler staple "$artifact"
xcrun stapler validate "$artifact"
spctl --assess "${assessment[@]}" --verbose=4 "$artifact"
cp "$scratch/submission.json" "$2"
