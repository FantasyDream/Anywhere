import {copyFile, rm} from 'node:fs/promises';
import {buildNativePlugin} from '@anywhere/sdk/native-builder';

await rm('dist', {recursive: true, force: true});
await buildNativePlugin({
  entry: 'src/native-entry.mjs',
  outDir: 'dist',
  manifestPath: 'manifest.json',
  version: '0.8.0',
});
for (const [source, target] of [
  ['node_modules/jsonc-parser/LICENSE.md', 'jsonc-parser-LICENSE.txt'],
  ['node_modules/jsonpath-js/LICENSE', 'jsonpath-js-LICENSE.txt'],
  ['node_modules/@nyariv/sandboxjs/LICENSE', 'sandboxjs-LICENSE.txt'],
  ['node_modules/acorn/LICENSE', 'acorn-LICENSE.txt'],
])
  await copyFile(source, `dist/${target}`);
