#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "${ANYWHERE_EXAMPLES_READY:-0}" != 1 ]]; then
  if [[ "${ANYWHERE_SDK_READY:-0}" == 1 ]]; then
    python3 scripts/build-web-examples.py --sdk-ready
  else
    python3 scripts/build-web-examples.py
  fi
fi
for package in build/native-examples/dev.anywhere.json-workspace.awplugin \
  build/native-examples/dev.example.native-text-transform.awplugin \
  build/native-examples/dev.example.text-pad.awplugin; do
  cargo run -p anywhere-plugin --example inspect_native_package --locked -- "$package"
done
if ! cmp -s build/native-examples/dev.anywhere.json-workspace.awplugin crates/anywhere-core/resources/builtin-native-plugins/dev.anywhere.json-workspace.awplugin; then
  echo "built-in native dev.anywhere.json-workspace.awplugin is out of date; run python3 scripts/build-web-examples.py --sync-builtin" >&2
  exit 1
fi
cargo run -p anywhere-core --example native_sdk_conformance --locked -- build/native-examples/dev.anywhere.json-workspace.awplugin
