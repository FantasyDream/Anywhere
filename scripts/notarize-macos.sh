#!/bin/bash
# Submit the signed bundle and staple the ticket before building the distribution ZIP.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "$(uname -s)" != Darwin || $# -ne 2 ]]; then
  echo 'Usage: scripts/notarize-macos.sh build/Anywhere.app build/notarization.json' >&2
  exit 2
fi
app=$(python3 scripts/macos_app_path.py "$1")
: "${ANYWHERE_NOTARY_KEY:?Configure the base64 App Store Connect team API key}"
: "${ANYWHERE_NOTARY_KEY_ID:?Configure the App Store Connect API key ID}"
: "${ANYWHERE_NOTARY_ISSUER:?Configure the App Store Connect issuer ID}"

codesign --verify --deep --strict "$app"
signature=$(codesign -dv --verbose=4 "$app" 2>&1)
grep -q '^Authority=Developer ID Application: ' <<<"$signature"
grep -Eq '^CodeDirectory .*flags=0x[0-9a-f]+\([^)]*runtime' <<<"$signature"
grep -q '^Timestamp=' <<<"$signature"

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
umask 077
python3 - "$scratch/auth-key.p8" <<'PY'
import base64
import os
from pathlib import Path
import sys

Path(sys.argv[1]).write_bytes(base64.b64decode(os.environ['ANYWHERE_NOTARY_KEY'], validate=True))
PY

ditto -c -k --sequesterRsrc --keepParent "$app" "$scratch/submission.zip"
credentials=(--key "$scratch/auth-key.p8" --key-id "$ANYWHERE_NOTARY_KEY_ID" --issuer "$ANYWHERE_NOTARY_ISSUER")
xcrun notarytool submit "$scratch/submission.zip" "${credentials[@]}" \
  --wait --timeout 30m --output-format json >"$scratch/submission.json"
cat "$scratch/submission.json"
if ! jq -e '.status == "Accepted" and (.id | type == "string" and length > 0)' \
  "$scratch/submission.json" >/dev/null; then
  submission=$(jq -r '.id // empty' "$scratch/submission.json")
  if [[ -n "$submission" ]]; then
    xcrun notarytool log "$submission" "${credentials[@]}"
  fi
  exit 1
fi
xcrun stapler staple "$app"
xcrun stapler validate "$app"
cp "$scratch/submission.json" "$2"
