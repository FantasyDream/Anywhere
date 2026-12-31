import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {access, mkdtemp, readFile, rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {dirname, join} from 'node:path';
import test from 'node:test';
import {fileURLToPath, pathToFileURL} from 'node:url';

const sdk = dirname(dirname(fileURLToPath(import.meta.url)));
const cli = join(sdk, 'tools/anywhere-plugin.mjs');

function runCli(args, cwd) {
  return execFileSync(process.execPath, [cli, ...args], {
    cwd,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  });
}

async function loadNativePlugin(project, source) {
  const nativeModule = pathToFileURL(
    join(project, 'vendor/plugin-sdk/dist/native.js'),
  ).href;
  const executable = source.replace(
    "'@anywhere/sdk/native'",
    JSON.stringify(nativeModule),
  );
  assert.notEqual(executable, source);
  return import(
    `data:text/javascript;base64,${Buffer.from(executable).toString('base64')}`
  );
}

test('init --template native creates a self-contained text workspace', async t => {
  const root = await mkdtemp(join(tmpdir(), 'anywhere-native-cli-'));
  t.after(() => rm(root, {recursive: true, force: true}));
  const project = join(root, 'my-tool');

  const output = runCli(['init', project, '--template', 'native'], root);
  assert.match(output, /npm run build\nnpm run validate\nnpm run pack/);
  assert.match(output, /This workspace runs without a WebView/);

  await assert.rejects(access(join(project, 'index.html')));
  await assert.rejects(access(join(project, 'src/main.js')));
  await assert.rejects(access(join(project, 'vendor/plugin-sdk/test')));
  await assert.rejects(
    access(join(project, 'vendor/plugin-sdk/tools/anywhere-plugin.test.mjs')),
  );
  await access(join(project, 'build.mjs'));
  await access(join(project, 'tsconfig.json'));
  await access(
    join(
      project,
      'vendor/plugin-sdk/schemas/native-plugin-manifest-editor.schema.json',
    ),
  );

  const source = await readFile(join(project, 'src/main.ts'), 'utf8');
  assert.match(source, /const PLUGIN_ID = 'dev\.example\.my-tool';/);
  assert.match(source, /const PLUGIN_NAME = 'My Tool';/);
  assert.doesNotMatch(source, /formula:\s*readText/);

  const pkg = JSON.parse(await readFile(join(project, 'package.json'), 'utf8'));
  assert.equal(pkg.name, 'anywhere-my-tool');
  assert.equal(pkg.scripts.build, 'node build.mjs');
  assert.equal(pkg.scripts.validate, 'anywhere-plugin validate');
  assert.equal(
    pkg.scripts.pack,
    'anywhere-plugin pack --output output/my-tool.awplugin',
  );
  assert.equal(pkg.scripts.dev, 'npm run build && anywhere-plugin test');
  assert.equal(pkg.scripts.check, 'tsc --noEmit');
  assert.deepEqual(pkg.devDependencies, {
    esbuild: '0.28.2',
    typescript: '7.0.2',
    '@anywhere/sdk': 'file:vendor/plugin-sdk',
  });

  const manifest = JSON.parse(
    await readFile(join(project, 'manifest.json'), 'utf8'),
  );
  assert.equal(manifest.id, 'dev.example.my-tool');
  assert.equal(manifest.name, 'My Tool');
  assert.equal(manifest.apiVersion, '1');
  assert.equal(manifest.entry, 'dist/plugin.js');
  assert.equal(manifest.commands[0].title, 'My Tool');
  assert.equal(manifest.commands[0].runtime, 'workspace');

  runCli(['validate'], project);
});

test('native workspace reads source text directly and writes uppercase output', async t => {
  const root = await mkdtemp(join(tmpdir(), 'anywhere-native-run-'));
  t.after(() => rm(root, {recursive: true, force: true}));
  const project = join(root, 'native-run');
  runCli(['init', project, '--template', 'native'], root);
  const source = await readFile(join(project, 'src/main.ts'), 'utf8');
  const {default: plugin} = await loadNativePlugin(project, source);

  const previous = {
    read: globalThis.__anywhereNativeRead,
    write: globalThis.__anywhereNativeWrite,
  };
  t.after(() => {
    for (const [name, value] of [
      ['__anywhereNativeRead', previous.read],
      ['__anywhereNativeWrite', previous.write],
    ]) {
      if (value === undefined) delete globalThis[name];
      else globalThis[name] = value;
    }
  });

  const body = `${'a'.repeat(70 * 1024)}😀`;
  const sourceHandle = {
    id: 'source',
    generation: 3,
    bytes: Buffer.byteLength(body),
  };
  const expected = body.toUpperCase();
  const written = [];
  let reads = 0;
  globalThis.__anywhereNativeRead = raw => {
    assert.deepEqual(JSON.parse(raw), sourceHandle);
    reads++;
    return body;
  };
  globalThis.__anywhereNativeWrite = text => {
    written.push(text);
    return {
      id: `written-${written.length}`,
      generation: 4,
      bytes: Buffer.byteLength(text),
    };
  };

  const opened = await plugin.__anywhereDispatch({
    event: 'open',
    requestId: 'open-1',
    commandId: 'open',
    context: {typeId: 'core.text', text: sourceHandle},
  });
  assert.deepEqual(opened.result, {source: sourceHandle, mode: 'text'});
  assert.equal(Object.hasOwn(opened.result, 'formula'), false);

  const computed = await plugin.__anywhereDispatch({
    event: 'compute',
    requestId: 'compute-1',
    commandId: 'open',
    request: {
      source: sourceHandle,
      mode: 'text',
      formula: '',
      indentation: 0,
      selection: {start: 0, end: 0, direction: 'none'},
    },
  });
  assert.equal(reads, 1);
  assert.deepEqual(written, [expected]);
  assert.deepEqual(computed.result, {
    output: {
      id: 'written-1',
      generation: 4,
      bytes: Buffer.byteLength(expected),
    },
  });
});

test('init --template list creates an API 2 native list without a WebView', async t => {
  const root = await mkdtemp(join(tmpdir(), 'anywhere-list-cli-'));
  t.after(() => rm(root, {recursive: true, force: true}));
  const project = join(root, 'my-list');

  const output = runCli(['init', project, '--template', 'list'], root);
  assert.match(output, /npm run build\nnpm run validate\nnpm run pack/);
  assert.match(output, /This workspace runs without a WebView/);

  await assert.rejects(access(join(project, 'index.html')));
  await assert.rejects(access(join(project, 'src/main.js')));
  await access(join(project, 'src/main.ts'));
  await access(join(project, 'build.mjs'));
  await access(join(project, 'tsconfig.json'));
  await access(
    join(
      project,
      'vendor/plugin-sdk/schemas/web-plugin-manifest-editor.schema.json',
    ),
  );

  assert.equal(
    await readFile(join(project, 'build.mjs'), 'utf8'),
    await readFile(join(sdk, 'templates/background/build.mjs'), 'utf8'),
  );
  assert.equal(
    await readFile(join(project, 'tsconfig.json'), 'utf8'),
    await readFile(join(sdk, 'templates/background/tsconfig.json'), 'utf8'),
  );

  const source = await readFile(join(project, 'src/main.ts'), 'utf8');
  assert.match(source, /defineListCommand/);
  assert.match(source, /host\.clipboard\.writeText\(/);
  assert.doesNotMatch(source, /\bdocument\.|\bwindow\./);

  const pkg = JSON.parse(await readFile(join(project, 'package.json'), 'utf8'));
  assert.equal(pkg.name, 'anywhere-my-list');
  assert.equal(pkg.scripts.build, 'node build.mjs');
  assert.equal(pkg.scripts.validate, 'anywhere-plugin validate');
  assert.equal(pkg.scripts.test, 'anywhere-plugin test');
  assert.equal(
    pkg.scripts.pack,
    'anywhere-plugin pack --output output/my-list.awplugin',
  );
  assert.equal(pkg.scripts.dev, 'npm run build && anywhere-plugin test');
  assert.equal(pkg.scripts.check, 'tsc --noEmit');
  assert.deepEqual(pkg.devDependencies, {
    esbuild: '0.28.2',
    typescript: '7.0.2',
    '@anywhere/sdk': 'file:vendor/plugin-sdk',
  });

  const manifest = JSON.parse(
    await readFile(join(project, 'manifest.json'), 'utf8'),
  );
  assert.equal(
    manifest.$schema,
    './vendor/plugin-sdk/schemas/web-plugin-manifest-editor.schema.json',
  );
  assert.deepEqual(manifest.platforms, ['macos', 'windows']);
  assert.equal(manifest.id, 'dev.example.my-list');
  assert.equal(manifest.name, 'My List');
  assert.equal(manifest.apiVersion, '2');
  assert.equal(Object.hasOwn(manifest, 'entry'), false);
  assert.equal(manifest.background.entry, 'dist/background.js');
  assert.deepEqual(manifest.permissions, [{name: 'clipboard.writeText'}]);
  assert.equal(manifest.commands.length, 1);
  assert.equal(manifest.commands[0].title, 'My List');
  assert.equal(manifest.commands[0].runtime, 'list');
  assert.equal(manifest.commands[0].entrypoint, 'phrases');

  runCli(['validate'], project);
});

test('init defaults to native and preserves background templates', async t => {
  const root = await mkdtemp(join(tmpdir(), 'anywhere-existing-options-'));
  t.after(() => rm(root, {recursive: true, force: true}));

  const cases = [
    {
      name: 'native-tool',
      options: [],
      files: ['src/main.ts', 'tsconfig.json', 'build.mjs'],
      background: false,
      hasCheck: true,
    },
    {
      name: 'background-tool',
      options: ['--background'],
      files: ['src/main.ts', 'tsconfig.json', 'build.mjs'],
      background: true,
      hasCheck: true,
    },
  ];

  for (const scenario of cases) {
    const project = join(root, scenario.name);
    runCli(['init', project, ...scenario.options], root);
    for (const file of scenario.files) await access(join(project, file));
    const manifest = JSON.parse(
      await readFile(join(project, 'manifest.json'), 'utf8'),
    );
    assert.equal(manifest.apiVersion, scenario.background ? '2' : '1');
    assert.equal(Boolean(manifest.background), scenario.background);
    const pkg = JSON.parse(
      await readFile(join(project, 'package.json'), 'utf8'),
    );
    assert.equal(Object.hasOwn(pkg.scripts, 'check'), scenario.hasCheck);
  }
});

test('init rejects invalid templates, duplicate options, and conflicts', async t => {
  const root = await mkdtemp(join(tmpdir(), 'anywhere-cli-options-'));
  t.after(() => rm(root, {recursive: true, force: true}));

  for (const args of [
    ['init', join(root, 'bad-template'), '--template', 'web'],
    ['init', join(root, 'mixed-options'), '--template', 'native', '--ts'],
    ['init', join(root, 'list-mixed'), '--template', 'list', '--background'],
    [
      'init',
      join(root, 'duplicate-template'),
      '--template',
      'list',
      '--template',
      'native',
    ],
    ['init', join(root, 'duplicate-flag'), '--ts', '--ts'],
    ['init', join(root, 'conflicting-flags'), '--background', '--hybrid'],
  ]) {
    assert.throws(() => runCli(args, root), /Usage:|Unknown option/);
  }
});
