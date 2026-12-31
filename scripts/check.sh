#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
python3 scripts/check-code-style.py
python3 -m unittest discover -s scripts/tests -p test_code_style.py
python3 -m unittest discover -s scripts/tests -p test_macos_app_path.py
python3 -m unittest discover -s scripts/tests -p test_macos_packaging.py
python3 -m unittest discover -s scripts/tests -p test_macos_memory_sampler.py
python3 -m unittest discover -s scripts/tests -p test_windows_packaging.py
python3 -m unittest discover -s scripts/tests -p test_desktop_acceptance.py
python3 -m unittest discover -s scripts/tests -p test_release_assets.py
python3 scripts/check-versions.py
python3 -m unittest discover -s scripts/tests -p test_versions.py
python3 scripts/check-npm-sources.py
python3 -m unittest discover -s scripts/tests -p test_npm_sources.py
python3 scripts/check-localizations.py
python3 scripts/generate-native-localizations.py --check
python3 scripts/generate-design-tokens.py --check
python3 -m unittest discover -s scripts/tests -p test_design_tokens.py
python3 scripts/generate-gpui-localizations.py --check
python3 -m unittest discover -s scripts/tests -p test_gpui_localizations.py
plutil -lint crates/anywhere-gpui/macos/Info.plist crates/anywhere-gpui/macos/Release.entitlements
python3 scripts/generate-file-types.py --check
python3 scripts/generate-runtime-policies.py --check
cargo run -p anywhere-core --example generate_feature_catalog --locked -- --check
cargo run -p anywhere-protocol --features web-schema --example generate_web_plugin_schema --locked -- --check
cargo run -p anywhere-protocol --features web-schema --example generate_web_sdk_contract --locked -- --check
cargo run -p anywhere-protocol --features web-schema --example generate_native_plugin_schema --locked -- --check
cargo run -p anywhere-protocol --features web-schema --example generate_native_sdk_contract --locked -- --check
cargo run -p anywhere-plugin --example generate_web_path_folding --locked -- --check
python3 scripts/generate-docs.py --check
python3 scripts/check-docs.py
python3 -m unittest discover -s scripts/tests -p test_docs.py
scripts/check-macos-menu.sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --lib --bins --locked -- -W clippy::too_many_lines -D warnings
scripts/check-web-sdk.sh
ANYWHERE_SDK_READY=1 scripts/check-web-examples.sh
ANYWHERE_EXAMPLES_READY=1 scripts/check-native-examples.sh
python3 scripts/check-architecture.py
