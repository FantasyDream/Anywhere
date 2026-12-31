import {readFile} from 'node:fs/promises';
import {buildNativePlugin} from '@anywhere/sdk/native-builder';

const pkg = JSON.parse(await readFile('package.json', 'utf8'));
await buildNativePlugin({
  entry: 'src/main.ts',
  outDir: 'dist',
  manifestPath: 'manifest.json',
  version: pkg.version,
});
