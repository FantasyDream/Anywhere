import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {
  copyFile,
  mkdir,
  mkdtemp,
  readFile,
  rm,
  stat,
  writeFile,
} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import test from 'node:test';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';

const execFileAsync = promisify(execFile);
const schemaNames = [
  'web-plugin-manifest.schema.json',
  'web-plugin-manifest-editor.schema.json',
  'web-plugin-bridge.schema.json',
  'native-plugin-manifest.schema.json',
  'native-plugin-manifest-editor.schema.json',
  'native-plugin-bridge.schema.json',
];

test('fonts.css keeps its entry point and uses system font stacks', async () => {
  const css = await readFile(
    new URL('../styles/fonts.css', import.meta.url),
    'utf8',
  );
  assert.match(css, /--aw-font-ui:\s*system-ui,\s*sans-serif\s*;/);
  assert.match(
    css,
    /--aw-font-mono:\s*ui-monospace,\s*Menlo,\s*Consolas,\s*monospace\s*;/,
  );
  assert.doesNotMatch(css, /@font-face|\burl\s*\(|\.(?:ttf|otf|woff2?)\b/i);
});

test('prepack removes stale generated files and copies only schemas', async t => {
  const root = await mkdtemp(join(tmpdir(), 'anywhere-sdk-prepack-'));
  t.after(() => rm(root, {recursive: true, force: true}));

  const sdk = join(root, 'plugins', 'plugin-sdk');
  const tools = join(sdk, 'tools');
  const resources = join(root, 'resources');
  const fonts = join(sdk, 'styles', 'fonts');
  const schemas = join(sdk, 'schemas');
  await mkdir(tools, {recursive: true});
  await mkdir(resources, {recursive: true});
  await mkdir(fonts, {recursive: true});
  await mkdir(schemas, {recursive: true});

  await writeFile(join(fonts, 'FiraMono-Regular.ttf'), 'stale font');
  await writeFile(join(fonts, 'fira-mono.txt'), 'stale license');
  await writeFile(join(schemas, 'retired.schema.json'), 'stale schema');
  for (const name of schemaNames) {
    await writeFile(join(resources, name), name);
  }

  const script = join(tools, 'copy-schemas.mjs');
  await copyFile(
    fileURLToPath(new URL('../tools/copy-schemas.mjs', import.meta.url)),
    script,
  );
  await execFileAsync(process.execPath, [script]);

  await assert.rejects(stat(fonts), {code: 'ENOENT'});
  await assert.rejects(stat(join(schemas, 'retired.schema.json')), {
    code: 'ENOENT',
  });
  for (const name of schemaNames) {
    assert.equal(await readFile(join(schemas, name), 'utf8'), name);
  }
});
