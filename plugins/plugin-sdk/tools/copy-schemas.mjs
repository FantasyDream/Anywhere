import {copyFile, cp, mkdir} from 'node:fs/promises';

const target = new URL('../schemas/', import.meta.url);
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

const fonts = new URL('../styles/fonts/', import.meta.url);
await cp(new URL('../../../resources/fonts/', import.meta.url), fonts, {
  recursive: true,
});
for (const name of ['fira-mono.txt', 'noto-sans-sc.txt']) {
  await copyFile(
    new URL(`../../../resources/licenses/${name}`, import.meta.url),
    new URL(name, fonts),
  );
}
