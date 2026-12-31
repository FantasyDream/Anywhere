import {rm} from 'node:fs/promises';
import {buildNativePlugin} from '@anywhere/sdk/native-builder';

await rm('dist', {recursive: true, force: true});
await buildNativePlugin({
  entry: 'src/native-entry.mjs',
  outDir: 'dist',
  manifestPath: 'manifest.json',
  version: '0.1.0',
});
