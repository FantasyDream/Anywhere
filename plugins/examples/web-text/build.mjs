import {rm} from 'node:fs/promises';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import {buildNativePlugin} from '../../plugin-sdk/tools/native.mjs';

const require = createRequire(
  new URL('../json-workspace/package.json', import.meta.url),
);
const esbuild = require('esbuild');
const sdkNative = fileURLToPath(
  new URL('../../plugin-sdk/dist/native.js', import.meta.url),
);

await rm('dist', {recursive: true, force: true});
await buildNativePlugin({
  entry: 'src/native-entry.mjs',
  outDir: 'dist',
  manifestPath: 'manifest.json',
  version: '2.0.0',
  esbuild,
  alias: {'@anywhere/sdk/native': sdkNative},
});
