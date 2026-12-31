#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
OUT="$ROOT/build/plugin-sdk"
mkdir -p "$OUT"
(
  cd plugins/plugin-sdk
  npm pack --json --pack-destination "$OUT"
) >"$OUT/pack.json"
node --input-type=module - "$OUT" <<'JS'
import {createHash} from 'node:crypto';
import {readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const out = process.argv[2];
const [result] = JSON.parse(await readFile(join(out, 'pack.json'), 'utf8'));
const files = new Set(result.files.map(file => file.path));
for (const path of [
  'dist/background.js',
  'dist/native.js',
  'tools/anywhere-plugin.mjs',
  'tools/native.mjs',
  'templates/native/src/main.ts',
  'templates/native/build.mjs',
  'templates/native/manifest.json',
  'templates/list/manifest.json',
  'templates/list/src/main.ts',
  'tools/list-test.mjs',
  'tools/unicode-case-fold.json',
  'tools/skill/SKILL.md',
  'styles/tokens.css',
  'styles/fonts.css',
  'schemas/web-plugin-manifest-editor.schema.json',
  'schemas/web-plugin-bridge.schema.json',
  'schemas/native-plugin-manifest.schema.json',
  'schemas/native-plugin-manifest-editor.schema.json',
  'schemas/native-plugin-bridge.schema.json',
  'LICENSE',
]) {
  if (!files.has(path)) throw new Error(`SDK archive is missing ${path}`);
}
if ([...files].some(path => ['dist/index.js', 'dist/mock.js', 'tools/dev.mjs'].includes(path) || path.endsWith('package.py') || path.includes('vendor/'))) {
  throw new Error('SDK archive contains retired or redundant files');
}
const styles = [...files].filter(path => path.startsWith('styles/'));
const expectedStyles = ['styles/fonts.css', 'styles/tokens.css'];
const unexpectedStyles = styles.filter(path => !expectedStyles.includes(path));
if (unexpectedStyles.length) {
  throw new Error(`SDK archive contains unexpected style files: ${unexpectedStyles.join(', ')}`);
}
if ([...files].some(path => /\.(?:ttf|otf|woff2?)$/i.test(path))) {
  throw new Error('SDK archive contains bundled font files');
}
const archive = await readFile(join(out, result.filename));
const sha256 = createHash('sha256').update(archive).digest('hex');
await writeFile(join(out, `${result.filename}.sha256`), `${sha256}  ${result.filename}\n`);
console.log(join(out, result.filename));
JS
