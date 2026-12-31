import assert from 'node:assert/strict';
import test from 'node:test';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
import {buildNativePlugin} from '@anywhere/sdk/native-builder';

const entry = resolve(
  new URL('../src/native-entry.mjs', import.meta.url).pathname,
);

test('manifest exposes a generic dual-pane workspace', async t => {
  const root = await mkdtemp(join(tmpdir(), 'aw-native-text-'));
  t.after(() => rm(root, {recursive: true, force: true}));
  const outDir = join(root, 'dist');
  const manifestPath = join(root, 'manifest.json');
  let buildOptions;
  const result = await buildNativePlugin({
    entry,
    outDir,
    manifestPath,
    version: '0.1.0',
    esbuild: {
      async build(options) {
        buildOptions = options;
        await writeFile(options.outfile, 'export default {};\n');
      },
    },
  });

  assert.deepEqual(buildOptions, {
    entryPoints: [entry],
    outfile: join(outDir, 'plugin.js'),
    bundle: true,
    format: 'esm',
    platform: 'neutral',
    mainFields: ['module', 'main'],
    target: 'esnext',
    minify: true,
    legalComments: 'eof',
  });
  const manifest = JSON.parse(await readFile(manifestPath, 'utf8'));
  assert.deepEqual(manifest, result.manifest);
  assert.equal(manifest.id, 'dev.example.native-text-transform');
  assert.equal(manifest.name, 'Text Transform');
  assert.deepEqual(manifest.permissions, [
    {name: 'context.read', types: ['core.text']},
    {name: 'clipboard.writeText'},
  ]);
  assert.deepEqual(manifest.storageKeys, []);
  assert.deepEqual(manifest.resolvers, []);
  assert.equal(manifest.commands.length, 1);
  const [workspace] = manifest.commands;
  assert.equal(workspace.id, 'transform');
  assert.equal(workspace.runtime, 'workspace');
  assert.equal(workspace.entrypoint, 'transform');
  assert.equal(workspace.inputPolicy, 'optional');
  assert.deepEqual(workspace.accepts, ['core.text']);
  assert.deepEqual(
    workspace.page.modes.map(mode => [mode.id, mode.prefix]),
    [
      ['upper', ''],
      ['lower', ''],
      ['title', ''],
      ['reverse', ''],
      ['clean', ''],
    ],
  );
  assert.deepEqual(
    workspace.page.actions.map(action => [action.id, action.kind]),
    [
      ['copy-upper', 'plugin'],
      ['copy-result', 'copyResult'],
    ],
  );
  assert.equal(workspace.page.debounceMs, 300);
  for (const hidden of ['onOpen', 'onCompute', 'onAction', 'handler'])
    assert.equal(Object.hasOwn(workspace, hidden), false);
});

test('dispatch transforms open, compute and action through text handles', async t => {
  const buffers = new Map();
  let sequence = 0;
  const previous = {
    read: globalThis.__anywhereNativeRead,
    write: globalThis.__anywhereNativeWrite,
    call: globalThis.__anywhereNativeCall,
  };
  const write = text => {
    const handle = {
      id: `buffer-${++sequence}`,
      generation: 1,
      bytes: Buffer.byteLength(text),
    };
    buffers.set(handle.id, text);
    return handle;
  };
  globalThis.__anywhereNativeRead = raw => {
    const handle = JSON.parse(raw);
    assert.ok(buffers.has(handle.id));
    return buffers.get(handle.id);
  };
  globalThis.__anywhereNativeWrite = write;
  globalThis.__anywhereNativeCall = () => null;
  t.after(() => {
    for (const [name, value] of [
      ['__anywhereNativeRead', previous.read],
      ['__anywhereNativeWrite', previous.write],
      ['__anywhereNativeCall', previous.call],
    ]) {
      if (value === undefined) delete globalThis[name];
      else globalThis[name] = value;
    }
  });

  const {default: plugin} = await import(pathToFileURL(entry).href);
  assert.equal(typeof plugin.__anywhereDispatch, 'function');

  const source = write('MiXeD text');
  const opened = await plugin.__anywhereDispatch({
    event: 'open',
    requestId: 'open-1',
    context: {text: source},
    mode: 'upper',
  });
  assert.equal(opened.response, 'open');
  assert.equal(opened.requestId, 'open-1');
  assert.equal(buffers.get(opened.result.source.id), 'MiXeD text');

  assert.deepEqual(
    await plugin.__anywhereDispatch({
      event: 'open',
      requestId: 'open-empty',
    }),
    {response: 'open', requestId: 'open-empty', result: {}},
  );

  const computed = await plugin.__anywhereDispatch({
    event: 'compute',
    requestId: 'compute-1',
    request: {
      source,
      mode: 'upper',
      formula: '',
      indentation: 2,
      selection: {start: 0, end: 0, direction: 'none'},
    },
  });
  assert.equal(computed.response, 'compute');
  assert.equal(computed.requestId, 'compute-1');
  assert.equal(buffers.get(computed.result.output.id), 'MIXED TEXT');
  assert.deepEqual(computed.result.spans, []);

  const lowered = await plugin.__anywhereDispatch({
    event: 'compute',
    requestId: 'compute-2',
    request: {
      source,
      mode: 'lower',
      formula: '',
      indentation: 2,
      selection: {start: 0, end: 0, direction: 'none'},
    },
  });
  assert.equal(buffers.get(lowered.result.output.id), 'mixed text');

  const titled = await plugin.__anywhereDispatch({
    event: 'compute',
    requestId: 'compute-3',
    request: {
      source: write('hello, anywhere WORLD'),
      mode: 'title',
      formula: '',
      indentation: 2,
      selection: {start: 0, end: 0, direction: 'none'},
    },
  });
  assert.equal(buffers.get(titled.result.output.id), 'Hello, Anywhere World');

  const reversed = await plugin.__anywhereDispatch({
    event: 'compute',
    requestId: 'compute-4',
    request: {
      source: write('Hi👍!'),
      mode: 'reverse',
      formula: '',
      indentation: 2,
      selection: {start: 0, end: 0, direction: 'none'},
    },
  });
  assert.equal(buffers.get(reversed.result.output.id), '!👍iH');

  const cleanedCrlf = await plugin.__anywhereDispatch({
    event: 'compute',
    requestId: 'compute-5',
    request: {
      source: write('one\r\n  \r\ntwo\r\n'),
      mode: 'clean',
      formula: '',
      indentation: 2,
      selection: {start: 0, end: 0, direction: 'none'},
    },
  });
  assert.equal(buffers.get(cleanedCrlf.result.output.id), 'one\r\ntwo');

  const cleanedLf = await plugin.__anywhereDispatch({
    event: 'compute',
    requestId: 'compute-6',
    request: {
      source: write('one\n\n\ttwo\n'),
      mode: 'clean',
      formula: '',
      indentation: 2,
      selection: {start: 0, end: 0, direction: 'none'},
    },
  });
  assert.equal(buffers.get(cleanedLf.result.output.id), 'one\n\ttwo');

  const copied = await plugin.__anywhereDispatch({
    event: 'action',
    requestId: 'action-1',
    actionId: 'copy-upper',
    contentVersion: 3,
    source,
    mode: 'upper',
    formula: '',
    indentation: 2,
    selection: {start: 0, end: 0, direction: 'none'},
    output: computed.result.output,
  });
  assert.equal(copied.response, 'action');
  assert.equal(copied.requestId, 'action-1');
  assert.equal(buffers.get(copied.result.copied.id), 'MIXED TEXT');
});
