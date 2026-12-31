#!/bin/bash
# Install isolated development tools; no changes to system packages or Git hooks.
set -euo pipefail
cd "$(dirname "$0")/.."

python3 -m venv .tools/code-style/python
.tools/code-style/python/bin/python -m pip install --disable-pip-version-check \
  --index-url https://pypi.org/simple -r scripts/code-style/requirements.txt
npm --prefix scripts/code-style ci --registry=https://registry.npmjs.org \
  --ignore-scripts --no-audit --no-fund
