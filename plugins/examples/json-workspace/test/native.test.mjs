import assert from 'node:assert/strict';
import test from 'node:test';
import {mkdtemp, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {build} from 'esbuild';
import {computeWorkspace} from '../src/native.mjs';
import {QueryEngine} from '../src/query.mjs';

const JSON_CONTEXT = 'plugin.dev.anywhere.json-workspace.json';
const sample = '{"users":[{"name":"Ada"},{"name":"林"}]}';
const formatted =
  '{\n  "users": [\n    {\n      "name": "Ada"\n    },\n    {\n      "name": "林"\n    }\n  ]\n}';
const formattedFourSpaces =
  '{\n    "users": [\n        {\n            "name": "Ada"\n        },\n        {\n            "name": "林"\n        }\n    ]\n}';

test('native computation runs without TextEncoder and preserves precision and diagnostics', () => {
  const saved = globalThis.TextEncoder;
  delete globalThis.TextEncoder;
  try {
    const result = computeWorkspace({
      source: '{"n":900719925474099312345,"users":[1,2]}',
      mode: 'jsonpath',
      formula: '$.n',
      spaces: 2,
    });
    assert.equal(result.output, '900719925474099312345');
    assert.equal(result.count, 1);
    assert.match(result.formatted, /\n/);
    assert.ok(result.spans.some(span => span.kind === 'key'));

    assert.equal(
      new QueryEngine().evaluate('[{"s":"中文🚀"}]', '$[0].s', 2, 'jsonpath')
        .output,
      '"中文🚀"',
    );
  } finally {
    globalThis.TextEncoder = saved;
  }
});

test('formatting success and formula failure stay independent', () => {
  const result = computeWorkspace({
    source: sample,
    mode: 'javascript',
    formula: '.users.map(',
    spaces: 2,
  });
  assert.equal(result.formatted, formatted);
  assert.equal(result.output, undefined);
  assert.equal(result.diagnostic.target, 'formula');
  assert.equal(result.diagnostic.code, 'QUERY_ERROR');
  assert.match(result.diagnostic.message, /Invalid JavaScript/);

  const invalid = computeWorkspace({
    source: '{"unterminated":',
    mode: 'jsonpath',
    formula: '$.x',
  });
  assert.equal(invalid.formatted, undefined);
  assert.equal(invalid.diagnostic.target, 'input');
  assert.ok(invalid.diagnostic.line >= 1);
  assert.ok(invalid.diagnostic.column >= 1);
});

test('sourceFormatted reuses the unchanged formatted body without reformatting', () => {
  const source = '[1, 0]';
  const reused = computeWorkspace({
    source,
    mode: 'jsonpath',
    formula: '$[0]',
    spaces: 2,
    sourceFormatted: true,
  });
  assert.equal(reused.formatted, undefined);
  assert.equal(reused.output, '1');

  const root = computeWorkspace({
    source,
    mode: 'jsonpath',
    formula: '$',
    spaces: 2,
    sourceFormatted: true,
  });
  assert.equal(root.formatted, undefined);
  assert.equal(root.output, source);

  const reformatted = computeWorkspace({
    source,
    mode: 'jsonpath',
    formula: '$',
    spaces: 2,
    sourceFormatted: false,
  });
  assert.equal(reformatted.formatted, '[\n  1,\n  0\n]');
});

test('object-dense documents stay within native budgets with and without a caret', () => {
  const source = `[${Array(15000).fill('{"a":123,"b":"v"}').join(',')}]`;
  assert.equal(source.length, 270001);
  const expectedOutput = '{\n  "a": 123,\n  "b": "v"\n}';
  for (const selection of [undefined, {start: 1, end: 1, direction: 'none'}]) {
    const result = computeWorkspace({
      source,
      mode: 'jsonpath',
      formula: '$[0]',
      spaces: 2,
      selection,
    });
    assert.equal(result.output, expectedOutput);
    assert.equal(result.count, 1);
    assert.equal(result.formatted.length, 540002);
    if (selection) assert.deepEqual(result.selection, selection);
  }
  const javascript = computeWorkspace({
    source,
    mode: 'javascript',
    formula: 'this.length',
    spaces: 2,
  });
  assert.equal(javascript.output, '15000');
  assert.equal(javascript.formatted.length, 540002);
});

test('formatting maps UTF-16 selections and highlights booleans distinctly', () => {
  const source = '{"flag":true,"nothing":null}';
  const start = source.indexOf('true') + 1;
  const result = computeWorkspace({
    source,
    mode: 'jsonpath',
    formula: '$.flag',
    spaces: 4,
    selection: {start, end: start + 3, direction: 'backward'},
  });
  assert.equal(result.output, 'true');
  assert.deepEqual(
    result.outputSpans.map(span => [
      span.kind,
      result.output.slice(span.start, span.end),
    ]),
    [['boolean', 'true']],
  );
  assert.equal(result.selection.direction, 'backward');
  assert.equal(
    result.formatted.slice(result.selection.start, result.selection.end),
    'rue',
  );
  assert.deepEqual(
    result.spans
      .filter(span => ['boolean', 'null'].includes(span.kind))
      .map(span => result.formatted.slice(span.start, span.end)),
    ['true', 'null'],
  );
});

const sdkStub = `
export const resolver = (id, accepts, produces, handler) => ({
  id, accepts, produces, handler,
});
export const workspace = (id, config) => ({id, config, workspace: true});
export const command = (id, config) => ({id, config, command: true});
export const readText = handle => globalThis.__anywhereNativeRead(handle);
export const writeText = text => globalThis.__anywhereNativeWrite(text);
export const readStorage = key =>
  globalThis.__anywhereNativeCall('storage.get', JSON.stringify({key}));
export const definePlugin = definition => {
  globalThis.__nativePluginDefinition = definition;
  return definition;
};
`;

async function loadEntry(t) {
  const directory = await mkdtemp(join(tmpdir(), 'aw-json-native-'));
  t.after(() => rm(directory, {recursive: true, force: true}));
  const entry = new URL('../src/native-entry.mjs', import.meta.url).pathname;
  const result = await build({
    entryPoints: [entry],
    bundle: true,
    format: 'esm',
    platform: 'neutral',
    mainFields: ['module', 'main'],
    target: 'es2022',
    write: false,
    plugins: [
      {
        name: 'native-sdk-stub',
        setup(builder) {
          builder.onResolve({filter: /^@anywhere\/sdk\/native$/}, () => ({
            path: 'native-sdk',
            namespace: 'native-sdk-stub',
          }));
          builder.onLoad(
            {filter: /^native-sdk$/, namespace: 'native-sdk-stub'},
            () => ({contents: sdkStub, loader: 'js'}),
          );
        },
      },
    ],
  });
  const bundle = join(directory, 'entry.mjs');
  await writeFile(bundle, result.outputFiles[0].contents);
  return import(pathToFileURL(bundle).href);
}

async function loadBuiltSdkBundle(t) {
  const directory = await mkdtemp(join(tmpdir(), 'aw-json-native-sdk-'));
  t.after(() => rm(directory, {recursive: true, force: true}));
  const entry = new URL('../src/native-entry.mjs', import.meta.url).pathname;
  const result = await build({
    entryPoints: [entry],
    bundle: true,
    format: 'esm',
    platform: 'neutral',
    mainFields: ['module', 'main'],
    target: 'es2022',
    write: false,
  });
  const bundle = join(directory, 'entry.mjs');
  await writeFile(bundle, result.outputFiles[0].contents);
  return import(pathToFileURL(bundle).href);
}

function mockHost(t, initialIndent = 2) {
  const buffers = new Map();
  const writes = [];
  let sequence = 0;
  const previous = {
    read: globalThis.__anywhereNativeRead,
    write: globalThis.__anywhereNativeWrite,
    call: globalThis.__anywhereNativeCall,
  };
  globalThis.__anywhereNativeRead = handle => {
    let parsed = handle;
    if (typeof handle === 'string' && handle.startsWith('{'))
      parsed = JSON.parse(handle);
    const id = parsed?.id ?? parsed;
    assert.ok(buffers.has(id), `Unknown handle: ${id}`);
    return buffers.get(id);
  };
  const store = text => {
    const id = `buffer-${++sequence}`;
    buffers.set(id, text);
    writes.push(text);
    return {id, generation: 1, bytes: Buffer.byteLength(text)};
  };
  globalThis.__anywhereNativeWrite = store;
  let indent = initialIndent;
  globalThis.__anywhereNativeCall = (method, raw) => {
    assert.equal(method, 'storage.get');
    assert.deepEqual(JSON.parse(raw), {key: 'indent'});
    return indent;
  };
  t.after(() => {
    for (const [name, value] of [
      ['__anywhereNativeRead', previous.read],
      ['__anywhereNativeWrite', previous.write],
      ['__anywhereNativeCall', previous.call],
    ]) {
      if (value === undefined) delete globalThis[name];
      else globalThis[name] = value;
    }
    delete globalThis.__nativePluginDefinition;
  });
  return {
    buffers,
    writes,
    write: store,
    setIndent: value => {
      indent = value;
    },
  };
}

test('native entry exposes static metadata and resolver/command handlers', async t => {
  const host = mockHost(t, 4);
  await loadEntry(t);
  const definition = globalThis.__nativePluginDefinition;
  assert.equal(definition.id, 'dev.anywhere.json-workspace');
  assert.deepEqual(definition.permissions, [
    'context.read',
    'clipboard.writeText',
    'storage.local',
  ]);
  assert.deepEqual(definition.contextTypes, ['core.text', JSON_CONTEXT]);
  assert.deepEqual(definition.storageKeys, ['indent']);

  const open = definition.commands.find(entry => entry.id === 'open');
  assert.equal(open.workspace, true);
  assert.equal(open.config.inputPolicy, 'optional');
  assert.equal(open.config.debounceMs, 300);
  assert.deepEqual(
    open.config.modes.map(mode => [mode.id, mode.prefix]),
    [
      ['javascript', 'this'],
      ['jsonpath', '$'],
    ],
  );
  assert.deepEqual(
    open.config.actions.map(action => [action.id, action.kind]),
    [
      ['copy-format', 'plugin'],
      ['copy-minify', 'plugin'],
      ['copy-escaped', 'plugin'],
      ['copy-result', 'copyResult'],
    ],
  );
  assert.deepEqual(open.config.localizedTitles, {
    en: 'JSON Workspace',
    zh: 'JSON 工作台',
  });

  const resolver = definition.resolvers[0];
  assert.equal(resolver.id, 'json-document');
  assert.deepEqual(resolver.accepts, ['core.text']);
  assert.deepEqual(resolver.produces, [JSON_CONTEXT]);
  const resolved = await resolver.handler({
    typeId: 'core.text',
    text: host.write(sample),
  });
  assert.deepEqual(resolved, [{typeId: JSON_CONTEXT, value: {text: sample}}]);

  const copy = definition.commands.find(entry => entry.id === 'copy-format');
  const copied = await copy.config.handler({
    typeId: JSON_CONTEXT,
    text: host.write(sample),
  });
  assert.equal(host.buffers.get(copied.copied.id), formattedFourSpaces);
  host.setIndent(2);
  const copiedTwoSpaces = await copy.config.handler({
    typeId: JSON_CONTEXT,
    text: host.write(sample),
  });
  assert.equal(host.buffers.get(copiedTwoSpaces.copied.id), formatted);
  const minified = definition.commands.find(
    entry => entry.id === 'copy-minify',
  );
  const minifiedResult = await minified.config.handler({
    typeId: JSON_CONTEXT,
    text: host.write('{"a": 1}'),
  });
  assert.equal(host.buffers.get(minifiedResult.copied.id), '{"a":1}');
});

test('native workspace handlers manage open, paste, compute and explicit actions', async t => {
  const host = mockHost(t);
  await loadEntry(t);
  const definition = globalThis.__nativePluginDefinition;
  const open = definition.commands.find(entry => entry.id === 'open').config;

  assert.deepEqual(await open.onOpen({}), {});
  const opened = await open.onOpen({
    context: {typeId: JSON_CONTEXT, text: host.write(sample)},
  });
  assert.equal(host.buffers.get(opened.source.id), sample);

  const escaped = JSON.stringify(sample);
  const pasted = await open.onPaste({
    wholeDocument: true,
    source: host.write(escaped),
  });
  assert.equal(pasted.consumed, true);
  assert.equal(host.buffers.get(pasted.replacement.id), sample);
  assert.deepEqual(
    await open.onPaste({
      wholeDocument: false,
      source: host.write(escaped),
    }),
    {consumed: false},
  );
  assert.deepEqual(
    await open.onPaste({
      wholeDocument: true,
      source: host.write(sample),
    }),
    {consumed: false},
  );

  const source = host.write('{"users":[{"name":"Ada"},{"name":"林"}]}');
  const computed = await open.onCompute({
    request: {
      source,
      mode: 'jsonpath',
      formula: '$.users[*].name',
      indentation: 2,
    },
  });
  assert.equal(host.buffers.get(computed.formatted.id), formatted);
  assert.notEqual(computed.output, computed.formatted);
  assert.equal(computed.count, 2);
  assert.equal(host.buffers.get(computed.output.id), '[\n  "Ada",\n  "林"\n]');
  assert.equal(
    await open
      .onCompute({
        request: {
          source,
          mode: 'javascript',
          formula: '.users.map(',
          indentation: 2,
        },
      })
      .then(reply => reply.diagnostics[0].target),
    'formula',
  );

  const acted = await open.onAction({
    actionId: 'copy-minify',
    source,
    indentation: 4,
  });
  assert.equal(host.buffers.get(acted.copied.id), sample);
});

test('the real SDK dispatcher and JSON handlers agree on native envelopes and handles', async t => {
  const host = mockHost(t, 2);
  const module = await loadBuiltSdkBundle(t);
  const plugin = module.default;
  assert.equal(typeof plugin.__anywhereDispatch, 'function');

  const resolve = await plugin.__anywhereDispatch({
    event: 'resolve',
    requestId: 'resolve-1',
    resolverId: 'json-document',
    input: {typeId: 'core.text', text: host.write(sample)},
  });
  assert.equal(resolve.response, 'resolve');
  assert.equal(resolve.requestId, 'resolve-1');
  assert.deepEqual(resolve.result, [
    {typeId: JSON_CONTEXT, value: {text: sample}},
  ]);

  const open = await plugin.__anywhereDispatch({
    event: 'open',
    requestId: 'open-1',
    context: {typeId: JSON_CONTEXT, text: host.write(JSON.stringify(sample))},
  });
  assert.equal(open.response, 'open');
  assert.equal(host.buffers.get(open.result.source.id), sample);

  const source = host.write(sample);
  const compute = await plugin.__anywhereDispatch({
    event: 'compute',
    requestId: 'compute-1',
    request: {
      source,
      mode: 'jsonpath',
      formula: '$.users[*].name',
      indentation: 2,
      selection: {start: 0, end: 0, direction: 'none'},
    },
  });
  assert.equal(compute.response, 'compute');
  assert.equal(compute.requestId, 'compute-1');
  assert.equal(compute.result.count, 2);
  assert.equal(
    host.buffers.get(compute.result.output.id),
    '[\n  "Ada",\n  "林"\n]',
  );

  const action = await plugin.__anywhereDispatch({
    event: 'action',
    requestId: 'action-1',
    actionId: 'copy-minify',
    contentVersion: 1,
    source,
    mode: 'jsonpath',
    formula: '',
    indentation: 2,
    selection: {start: 0, end: 0, direction: 'none'},
  });
  assert.equal(action.response, 'action');
  assert.equal(host.buffers.get(action.result.copied.id), sample);
});
