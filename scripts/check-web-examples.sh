#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "${ANYWHERE_SDK_READY:-0}" == 1 ]]; then
  python3 scripts/build-web-examples.py --sdk-ready
else
  python3 scripts/build-web-examples.py
fi
for package in build/web-examples/dev.example.json-summary.awplugin \
  build/web-examples/dev.example.issue-link.awplugin build/web-examples/dev.example.quick-snippets.awplugin build/web-examples/dev.example.selected-csv.awplugin; do
  cargo run -p anywhere-plugin --example inspect_web_package --locked -- "$package"
done
cargo run -p anywhere-core --example web_sdk_conformance --locked -- --background build/web-examples/dev.example.json-summary.awplugin
node plugins/plugin-sdk/tools/anywhere-plugin.mjs test plugins/examples/quick-snippets
cargo run -p anywhere-core --example web_sdk_conformance --locked -- --list build/web-examples/dev.example.quick-snippets.awplugin
node plugins/plugin-sdk/test/quickjs_text.mjs
scripts/check-plugin-starter.sh
