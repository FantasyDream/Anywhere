import {copyFile, mkdir, rm} from 'node:fs/promises';

const sdk = new URL('../', import.meta.url);
await rm(new URL('styles/fonts/', sdk), {recursive: true, force: true});

const target = new URL('schemas/', sdk);
await rm(target, {recursive: true, force: true});
await mkdir(target, {recursive: true});
for (const name of [
  'web-plugin-manifest.schema.json',
  'web-plugin-manifest-editor.schema.json',
  'web-plugin-bridge.schema.json',
  'native-plugin-manifest.schema.json',
  'native-plugin-manifest-editor.schema.json',
  'native-plugin-bridge.schema.json',
]) {
  await copyFile(
    new URL(`../../../resources/${name}`, import.meta.url),
    new URL(name, target),
  );
}
