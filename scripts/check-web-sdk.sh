#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
node -e 'if (Number(process.versions.node.split(".")[0]) < 22) throw new Error("Web SDK checks require Node.js 22 or newer")'
npm --prefix plugins/plugin-sdk ci --registry=https://registry.npmjs.org --ignore-scripts --no-audit --no-fund
npm --prefix plugins/plugin-sdk run check
npm --prefix plugins/plugin-sdk run build
npm --prefix plugins/plugin-sdk test
