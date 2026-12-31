import assert from 'node:assert/strict';
import test from 'node:test';
import {mkdir, mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {
  command,
  definePlugin,
  readStorage,
  removeStorage,
  startHttps,
  requestHttps,
  readText,
  resolver,
  workspace,
  writeStorage,
  writeText,
} from '../dist/native.js';
import {readManifest} from '../tools/manifest.mjs';
import {buildNativePlugin, parseNativeEntry} from '../tools/native.mjs';

function installNativeGlobals(t, overrides = {}) {
  const previous = {
    read: globalThis.__anywhereNativeRead,
    write: globalThis.__anywhereNativeWrite,
    call: globalThis.__anywhereNativeCall,
  };
  globalThis.__anywhereNativeRead = overrides.read ?? (() => '');
  globalThis.__anywhereNativeWrite =
    overrides.write ?? (() => ({id: 'written', generation: 1, bytes: 0}));
  globalThis.__anywhereNativeCall = overrides.call ?? (() => null);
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
}

test('native settings round trip through QuickJS JSON and preserve host errors', async t => {
  let saved;
  installNativeGlobals(t, {
    call(method, params) {
      const {key, value} = JSON.parse(params);
      if (key !== 'prefs') throw new Error('PERMISSION_DENIED');
      if (method === 'storage.set') {
        saved = value;
        return 'null';
      }
      assert.equal(method, 'storage.get');
      return JSON.stringify(saved);
    },
  });
  const prefs = {indent: 4, value: '中文', error: null};
  assert.equal(await writeStorage('prefs', prefs), undefined);
  assert.deepEqual(await readStorage('prefs'), prefs);
  await assert.rejects(writeStorage('other', true), {
    code: 'PERMISSION_DENIED',
  });
  globalThis.__anywhereNativeCall = () => {
    throw new Error('TOO_LARGE');
  };
  await assert.rejects(writeStorage('prefs', 'x'), {code: 'TOO_LARGE'});
});

test('native bridge accepts raw Core values and value envelopes', async t => {
  const handle = {id: 'source', generation: 3, bytes: 6};
  installNativeGlobals(t, {
    read: value => {
      assert.deepEqual(JSON.parse(value), handle);
      return '中文🚀';
    },
    write: text => {
      assert.equal(text, 'out');
      return {id: 'result', generation: 4, bytes: 3};
    },
    call: (method, raw) => {
      assert.equal(method, 'storage.get');
      assert.deepEqual(JSON.parse(raw), {key: 'indent'});
      return 4;
    },
  });

  assert.equal(readText(handle), '中文🚀');
  assert.deepEqual(writeText('out'), {
    id: 'result',
    generation: 4,
    bytes: 3,
  });
  assert.equal(await readStorage('indent'), 4);

  globalThis.__anywhereNativeRead = () => ({value: 'wrapped'});
  assert.equal(readText(handle), 'wrapped');
  globalThis.__anywhereNativeWrite = () => ({
    value: {id: 'wrapped', generation: 2, bytes: 1},
  });
  assert.deepEqual(writeText('x'), {id: 'wrapped', generation: 2, bytes: 1});
  globalThis.__anywhereNativeCall = () => ({value: 2});
  assert.equal(await readStorage('indent'), 2);
  globalThis.__anywhereNativeCall = () => null;
  assert.equal(await readStorage('indent'), null);

  globalThis.__anywhereNativeRead = () => ({
    error: {code: 'EXPIRED', message: 'stale handle'},
  });
  assert.throws(
    () => readText(handle),
    error => {
      assert.equal(error.code, 'EXPIRED');
      assert.match(error.message, /stale handle/);
      return true;
    },
  );
  globalThis.__anywhereNativeWrite = () => ({
    error: {code: 'PERMISSION_DENIED', message: 'denied'},
  });
  assert.throws(() => writeText('x'), {code: 'PERMISSION_DENIED'});
  globalThis.__anywhereNativeCall = () => ({
    error: {code: 'STORAGE_UNAVAILABLE', message: 'unavailable'},
  });
  await assert.rejects(readStorage('indent'), {code: 'STORAGE_UNAVAILABLE'});
});

test('definePlugin dispatches all events through request-bound envelopes', async () => {
  const derivedType = 'plugin.dev.example.native.document';
  const plugin = definePlugin({
    id: 'dev.example.native',
    name: 'Native Example',
    permissions: ['context.read', 'storage.local'],
    contextTypes: ['core.text', derivedType],
    storageKeys: ['indent'],
    resolvers: [
      resolver('document', 'core.text', derivedType, async input => {
        assert.equal(input.typeId, 'core.text');
        return [
          {
            typeId: derivedType,
            value: {text: '{"ok":true}'},
          },
        ];
      }),
    ],
    commands: [
      workspace('open', {
        title: 'Open',
        inputPolicy: 'none',
        onOpen: event => ({mode: event.mode ?? 'javascript'}),
        onPaste: event => ({consumed: event.wholeDocument}),
        onCompute: async event => ({count: event.request.formula.length}),
        onAction: event => ({message: event.actionId}),
      }),
      command('copy.compact', {
        title: 'Copy Compact',
        accepts: derivedType,
        inputPolicy: 'required',
        handler: async input => ({message: input.typeId}),
      }),
    ],
  });

  assert.equal(typeof plugin.__anywhereDispatch, 'function');
  assert.deepEqual(
    await plugin.__anywhereDispatch({
      event: 'resolve',
      requestId: 'resolve-1',
      resolverId: 'document',
      input: {typeId: 'core.text'},
    }),
    {
      response: 'resolve',
      requestId: 'resolve-1',
      result: [
        {
          typeId: derivedType,
          value: {text: '{"ok":true}'},
        },
      ],
    },
  );
  assert.deepEqual(
    await plugin.__anywhereDispatch({
      event: 'open',
      requestId: 'open-1',
      mode: 'jsonpath',
    }),
    {
      response: 'open',
      requestId: 'open-1',
      result: {mode: 'jsonpath'},
    },
  );
  assert.deepEqual(
    await plugin.__anywhereDispatch({
      event: 'contextChanged',
      requestId: 'context-1',
      mode: 'javascript',
    }),
    {
      response: 'contextChanged',
      requestId: 'context-1',
      result: {mode: 'javascript'},
    },
  );
  assert.deepEqual(
    await plugin.__anywhereDispatch({
      event: 'paste',
      requestId: 'paste-1',
      wholeDocument: true,
    }),
    {
      response: 'paste',
      requestId: 'paste-1',
      result: {consumed: true},
    },
  );
  assert.deepEqual(
    await plugin.__anywhereDispatch({
      event: 'compute',
      requestId: 'compute-1',
      request: {formula: 'this'},
    }),
    {
      response: 'compute',
      requestId: 'compute-1',
      result: {count: 4},
    },
  );
  assert.deepEqual(
    await plugin.__anywhereDispatch({
      event: 'action',
      requestId: 'action-1',
      actionId: 'copy-result',
    }),
    {
      response: 'action',
      requestId: 'action-1',
      result: {message: 'copy-result'},
    },
  );
  assert.deepEqual(
    await plugin.__anywhereDispatch({
      event: 'command',
      requestId: 'command-1',
      commandId: 'copy.compact',
      input: {typeId: derivedType},
    }),
    {
      response: 'command',
      requestId: 'command-1',
      result: {message: derivedType},
    },
  );

  await assert.rejects(
    plugin.__anywhereDispatch({
      event: 'command',
      requestId: 'command-2',
      commandId: 'missing',
      input: {},
    }),
    /Unknown command/,
  );
  await assert.rejects(
    plugin.__anywhereDispatch({
      event: 'resolve',
      requestId: 'resolve-2',
      resolverId: 'missing',
      input: {},
    }),
    /Unknown resolver/,
  );

  const second = definePlugin({
    id: 'dev.example.second',
    name: 'Second',
    permissions: [],
  });
  assert.notEqual(plugin.__anywhereDispatch, second.__anywhereDispatch);
  assert.equal(await second.__anywhereDispatch({event: 'dispose'}), undefined);
});

const nativeSource = `
import {command, definePlugin, resolver, workspace} from '@anywhere/sdk/native';

globalThis.__nativeEntryExecuted = true;
throw new Error('Native entry must not execute while packing');

const ID: string = 'dev.example.native';
const TITLE = 'Native Example';
const CONTEXT: string = 'plugin.dev.example.native.document';
const PERMISSIONS = ['context.read', 'clipboard.writeText', 'storage.local'] as const satisfies readonly string[];
const ACCEPTS = [CONTEXT] as const;
const TITLES = {en: TITLE, zh: '原生示例'} as const;
const MODE = {id: 'javascript', title: 'JavaScript', prefix: 'this'} as const;
const ACTION = {id: 'copy-result', title: 'Copy result', kind: 'copyResult'} as const;
const OPEN_CONFIG = {
  title: TITLE,
  localizedTitles: TITLES,
  keywords: ['native', 'tool'],
  accepts: ACCEPTS,
  inputPolicy: 'optional',
  modes: [MODE],
  actions: [ACTION],
  debounceMs: 450,
  onOpen: openWorkspace,
  onPaste: async event => ({consumed: event.wholeDocument}),
  onCompute: () => ({count: 1}),
  onAction: () => ({message: 'copied'}),
};

async function openWorkspace(event) {
  return {mode: event.mode};
}

async function copyCompact(input) {
  return {message: input.typeId};
}

const plugin = definePlugin({
  id: ID,
  name: TITLE,
  permissions: PERMISSIONS,
  contextTypes: ['core.text', CONTEXT],
  storageKeys: ['indent'],
  resolvers: [
    resolver('document', 'core.text', CONTEXT, resolveDocument),
  ],
  commands: [
    workspace('open', OPEN_CONFIG),
    command('copy.compact', {
      title: 'Copy Compact',
      subtitle: 'Minified JSON',
      icon: 'copy',
      keywords: ['copy', 'compact'],
      accepts: CONTEXT,
      inputPolicy: 'required',
      handler: copyCompact,
    }),
  ],
});

export default plugin;
`;

test('static parser resolves const references without executing the entry', () => {
  globalThis.__nativeEntryExecuted = false;
  try {
    const parsed = parseNativeEntry(nativeSource);
    assert.equal(globalThis.__nativeEntryExecuted, false);
    assert.equal(parsed.id, 'dev.example.native');
    assert.equal(parsed.name, 'Native Example');
    assert.deepEqual(parsed.permissions, [
      {
        name: 'context.read',
        types: ['core.text', 'plugin.dev.example.native.document'],
      },
      {name: 'clipboard.writeText'},
      {name: 'storage.local', keys: ['indent']},
    ]);
    assert.deepEqual(parsed.storageKeys, ['indent']);
    assert.deepEqual(parsed.resolvers, [
      {
        id: 'document',
        accepts: ['core.text'],
        produces: ['plugin.dev.example.native.document'],
      },
    ]);
    assert.equal(parsed.commands.length, 2);
    const [open, copy] = parsed.commands;
    assert.deepEqual(open, {
      id: 'open',
      title: 'Native Example',
      localizedTitles: {en: 'Native Example', zh: '原生示例'},
      keywords: ['native', 'tool'],
      accepts: ['plugin.dev.example.native.document'],
      inputPolicy: 'optional',
      entrypoint: 'open',
      runtime: 'workspace',
      page: {
        modes: [{id: 'javascript', title: 'JavaScript', prefix: 'this'}],
        actions: [
          {id: 'copy-result', title: 'Copy result', kind: 'copyResult'},
        ],
        debounceMs: 450,
      },
    });
    assert.deepEqual(copy, {
      id: 'copy.compact',
      title: 'Copy Compact',
      subtitle: 'Minified JSON',
      icon: 'copy',
      keywords: ['copy', 'compact'],
      accepts: ['plugin.dev.example.native.document'],
      inputPolicy: 'required',
      entrypoint: 'copy.compact',
      runtime: 'background',
    });
    for (const command of parsed.commands) {
      assert.equal(Object.hasOwn(command, 'handler'), false);
      assert.equal(Object.hasOwn(command, 'onOpen'), false);
      assert.equal(Object.hasOwn(command, 'onPaste'), false);
      assert.equal(Object.hasOwn(command, 'onCompute'), false);
      assert.equal(Object.hasOwn(command, 'onAction'), false);
    }
  } finally {
    delete globalThis.__nativeEntryExecuted;
  }
});

test('buildNativePlugin bundles statically and writes the generated manifest', async t => {
  const root = await mkdtemp(join(tmpdir(), 'aw-native-sdk-'));
  t.after(() => rm(root, {recursive: true, force: true}));
  const entry = join(root, 'src', 'native-entry.ts');
  const outDir = join(root, 'bundle');
  const manifestPath = join(root, 'manifest.json');
  await mkdir(join(root, 'src'), {recursive: true});
  await writeFile(entry, nativeSource);

  let received;
  const fakeEsbuild = {
    async build(options) {
      received = options;
      await writeFile(options.outfile, 'export const marker = "built";\n');
    },
  };
  const result = await buildNativePlugin({
    entry,
    outDir,
    manifestPath,
    version: '1.2.3',
    platforms: ['windows', 'macos'],
    icon: 'icon.png',
    esbuild: fakeEsbuild,
  });

  assert.deepEqual(received, {
    entryPoints: [resolve(entry)],
    outfile: join(resolve(outDir), 'plugin.js'),
    bundle: true,
    format: 'esm',
    platform: 'neutral',
    mainFields: ['module', 'main'],
    target: 'esnext',
    minify: true,
    legalComments: 'eof',
  });
  assert.match(await readFile(result.outfile, 'utf8'), /marker/);

  const manifest = JSON.parse(await readFile(manifestPath, 'utf8'));
  assert.deepEqual(manifest, {
    schemaVersion: 1,
    id: 'dev.example.native',
    name: 'Native Example',
    version: '1.2.3',
    apiVersion: '1',
    platforms: ['windows', 'macos'],
    entry: 'bundle/plugin.js',
    icon: 'icon.png',
    permissions: [
      {
        name: 'context.read',
        types: ['core.text', 'plugin.dev.example.native.document'],
      },
      {name: 'clipboard.writeText'},
      {name: 'storage.local', keys: ['indent']},
    ],
    storageKeys: ['indent'],
    resolvers: [
      {
        id: 'document',
        accepts: ['core.text'],
        produces: ['plugin.dev.example.native.document'],
      },
    ],
    commands: [
      {
        id: 'open',
        title: 'Native Example',
        localizedTitles: {en: 'Native Example', zh: '原生示例'},
        keywords: ['native', 'tool'],
        accepts: ['plugin.dev.example.native.document'],
        inputPolicy: 'optional',
        entrypoint: 'open',
        runtime: 'workspace',
        page: {
          modes: [{id: 'javascript', title: 'JavaScript', prefix: 'this'}],
          actions: [
            {id: 'copy-result', title: 'Copy result', kind: 'copyResult'},
          ],
          debounceMs: 450,
        },
      },
      {
        id: 'copy.compact',
        title: 'Copy Compact',
        subtitle: 'Minified JSON',
        icon: 'copy',
        keywords: ['copy', 'compact'],
        accepts: ['plugin.dev.example.native.document'],
        inputPolicy: 'required',
        entrypoint: 'copy.compact',
        runtime: 'background',
      },
    ],
  });
  assert.deepEqual(result.manifest, manifest);
});

test('static parser rejects unknown and dynamic fields before bundling', async t => {
  const sandbox = `
    const TITLE = readTitle();
    export default definePlugin({
      id: 'dev.example.bad',
      name: TITLE,
      permissions: ['context.read'],
      contextTypes: ['core.text'],
    });
  `;
  const dynamicError = (() => {
    try {
      parseNativeEntry(sandbox, 'bad.ts');
      return null;
    } catch (error) {
      return error;
    }
  })();
  assert.ok(dynamicError);
  assert.match(dynamicError.message, /^bad\.ts:\d+:\d+:/);
  assert.match(dynamicError.message, /static value/);

  const unknown = `
    export default definePlugin({
      id: 'dev.example.bad',
      name: 'Bad',
      permissions: [],
      mystery: true,
    });
  `;
  assert.throws(
    () => parseNativeEntry(unknown),
    /native-entry\.ts:\d+:\d+: Unknown field definePlugin\.mystery/,
  );

  const missingContext = `
    export default definePlugin({
      id: 'dev.example.bad',
      name: 'Bad',
      permissions: ['context.read'],
    });
  `;
  assert.throws(
    () => parseNativeEntry(missingContext),
    /context\.read requires definePlugin\.contextTypes/,
  );

  const root = await mkdtemp(join(tmpdir(), 'aw-native-invalid-'));
  t.after(() => rm(root, {recursive: true, force: true}));
  const entry = join(root, 'entry.js');
  await writeFile(entry, unknown);
  let built = false;
  await assert.rejects(
    buildNativePlugin({
      entry,
      outDir: join(root, 'dist'),
      esbuild: {
        async build() {
          built = true;
        },
      },
    }),
    /Unknown field/,
  );
  assert.equal(built, false);
});

test('static parser enforces inputPolicy and consistent accepts', () => {
  const source = config => `
    export default definePlugin({
      id: 'dev.example.policy',
      name: 'Policy',
      permissions: ['context.read'],
      contextTypes: ['core.text'],
      commands: [
        ${config}
      ],
    });
  `;
  assert.throws(
    () =>
      parseNativeEntry(
        source("workspace('open', {title: 'Open', accepts: ['core.text']})"),
      ),
    /Missing required field workspace\(open\)\.inputPolicy/,
  );
  assert.throws(
    () =>
      parseNativeEntry(
        source(
          "workspace('open', {title: 'Open', accepts: [], inputPolicy: 'sometimes'})",
        ),
      ),
    /inputPolicy must be "none", "optional", or "required"/,
  );
  assert.throws(
    () =>
      parseNativeEntry(
        source(
          "workspace('open', {title: 'Open', accepts: ['core.text'], inputPolicy: 'none'})",
        ),
      ),
    /accepts must be empty when inputPolicy is "none"/,
  );
  for (const inputPolicy of ['optional', 'required']) {
    assert.throws(
      () =>
        parseNativeEntry(
          source(
            `workspace('open', {title: 'Open', accepts: [], inputPolicy: '${inputPolicy}'})`,
          ),
        ),
      new RegExp(
        `accepts must not be empty when inputPolicy is "${inputPolicy}"`,
      ),
    );
  }
  assert.throws(
    () =>
      parseNativeEntry(
        source(
          "command('copy', {title: 'Copy', handler: input => input, allowEmpty: true})",
        ),
      ),
    /Unknown field command\(copy\)\.allowEmpty/,
  );
  assert.throws(
    () =>
      parseNativeEntry(
        source(
          "command('copy', {title: 'Copy', requires: ['core.text'], handler: input => input})",
        ),
      ),
    /Unknown field command\(copy\)\.requires/,
  );
});

test('native manifest validator enforces inputPolicy and rejects legacy flags', async t => {
  const root = await mkdtemp(join(tmpdir(), 'aw-native-manifest-'));
  t.after(() => rm(root, {recursive: true, force: true}));
  const nativeCommand = (id, inputPolicy, accepts = ['core.text']) => ({
    id,
    title: id,
    accepts,
    inputPolicy,
    entrypoint: id,
    runtime: 'background',
  });
  const manifest = {
    schemaVersion: 1,
    id: 'dev.example.policy',
    name: 'Policy',
    version: '0.1.0',
    apiVersion: '1',
    platforms: ['macos'],
    entry: 'dist/plugin.js',
    permissions: [{name: 'context.read', types: ['core.text']}],
    storageKeys: [],
    resolvers: [],
    commands: [
      nativeCommand('global', 'none', []),
      nativeCommand('optional', 'optional'),
      nativeCommand('required', 'required'),
    ],
  };
  const validate = async value => {
    await writeFile(join(root, 'manifest.json'), JSON.stringify(value));
    return readManifest(root);
  };
  await validate(manifest);

  await assert.rejects(
    validate({
      ...manifest,
      commands: [nativeCommand('global', 'none')],
    }),
    /Invalid command accepts for inputPolicy "none": global/,
  );
  await assert.rejects(
    validate({
      ...manifest,
      commands: [nativeCommand('optional', 'optional', [])],
    }),
    /Invalid command accepts for inputPolicy "optional": optional/,
  );

  for (const [legacy, value] of [
    ['allowEmpty', true],
    ['requireContext', true],
  ]) {
    const legacyCommand = nativeCommand('legacy', 'none', []);
    delete legacyCommand.inputPolicy;
    await assert.rejects(
      validate({
        ...manifest,
        commands: [{...legacyCommand, [legacy]: value}],
      }),
      /must use inputPolicy instead of allowEmpty\/requireContext/,
    );
  }
  const missingPolicy = nativeCommand('missing', 'none', []);
  delete missingPolicy.inputPolicy;
  await assert.rejects(
    validate({...manifest, commands: [missingPolicy]}),
    /Invalid command inputPolicy: missing/,
  );

  const workspace = {
    ...manifest,
    commands: [
      {
        id: 'open',
        title: 'Open',
        accepts: ['core.text'],
        inputPolicy: 'optional',
        entrypoint: 'open',
        runtime: 'workspace',
        page: {
          modes: [{id: 'formula', title: 'Formula', prefix: '$'}],
          actions: [{id: 'copy', title: 'Copy', kind: 'copyResult'}],
          debounceMs: 300,
        },
      },
    ],
  };
  await validate(workspace);
  await assert.rejects(
    validate({
      ...workspace,
      commands: [
        {
          ...workspace.commands[0],
          page: {
            ...workspace.commands[0].page,
            modes: [
              {id: 'formula', title: 'Formula', prefix: '$'},
              {id: 'formula', title: 'Again', prefix: '#'},
            ],
          },
        },
      ],
    }),
    /Invalid workspace mode: formula/,
  );
  await assert.rejects(
    validate({
      ...workspace,
      commands: [
        {
          ...workspace.commands[0],
          page: {
            ...workspace.commands[0].page,
            actions: [
              {id: 'copy', title: 'Copy', kind: 'copyResult'},
              {id: 'copy', title: 'Again', kind: 'plugin'},
            ],
          },
        },
      ],
    }),
    /Invalid workspace action: copy/,
  );
  await assert.rejects(
    validate({
      ...workspace,
      commands: [
        {
          ...workspace.commands[0],
          page: {
            ...workspace.commands[0].page,
            modes: [{id: 'formula', title: 'Formula', prefix: '模'.repeat(22)}],
          },
        },
      ],
    }),
    /Invalid workspace mode: formula/,
  );
  await validate({
    ...workspace,
    commands: [
      {
        ...workspace.commands[0],
        page: {
          ...workspace.commands[0].page,
          modes: [{id: 'formula', title: 'Formula', prefix: 'x'.repeat(64)}],
        },
      },
    ],
  });
  await assert.rejects(
    validate({...workspace, unexpected: true}),
    /manifest\.unexpected is unknown/,
  );
});

test('native manifest validator accepts optional null fields and omitted resolvers', async t => {
  const root = await mkdtemp(join(tmpdir(), 'aw-native-nullable-'));
  t.after(() => rm(root, {recursive: true, force: true}));
  const manifest = {
    schemaVersion: 1,
    id: 'dev.example.nullable',
    name: 'Nullable',
    version: '0.1.0',
    apiVersion: '1',
    platforms: ['macos'],
    entry: 'dist/plugin.js',
    icon: null,
    permissions: [{name: 'context.read', types: ['core.text']}],
    commands: [
      {
        id: 'open',
        title: 'Open',
        subtitle: null,
        icon: null,
        accepts: ['core.text'],
        inputPolicy: 'optional',
        entrypoint: 'open',
        runtime: 'workspace',
        page: {
          modes: [{id: 'formula', title: 'Formula', prefix: '$'}],
          actions: [
            {
              id: 'copy',
              title: 'Copy',
              icon: null,
              shortcut: null,
              kind: 'copyResult',
            },
          ],
        },
      },
      {
        id: 'copy',
        title: 'Copy',
        accepts: ['core.text'],
        inputPolicy: 'required',
        entrypoint: 'copy',
        runtime: 'background',
        page: null,
      },
    ],
  };
  const validate = async value => {
    await writeFile(join(root, 'manifest.json'), JSON.stringify(value));
    return readManifest(root);
  };
  await validate(manifest);
  await assert.rejects(
    validate({
      ...manifest,
      commands: [
        {
          ...manifest.commands[1],
          subtitle: 42,
        },
      ],
    }),
    /command subtitle|subtitle|invalid type/,
  );
});

test('static parser supports top-level workspace and command declarations', () => {
  const parsed = parseNativeEntry(`
    const OPEN = workspace('open', {
      title: 'Open',
      inputPolicy: 'none',
      modes: [{id: 'formula', title: 'Formula', prefix: '$'}],
      onOpen: () => ({}),
    });
    const COPY = command('copy', {
      title: 'Copy',
      accepts: ['core.text'],
      inputPolicy: 'required',
      handler: input => ({message: input.typeId}),
    });
    export default definePlugin({
      id: 'dev.example.refs',
      name: 'Refs',
      permissions: ['context.read'],
      contextTypes: ['core.text'],
      commands: [OPEN, COPY],
    });
  `);
  assert.deepEqual(
    parsed.commands.map(item => [item.id, item.runtime]),
    [
      ['open', 'workspace'],
      ['copy', 'background'],
    ],
  );
  assert.deepEqual(parsed.commands[1].accepts, ['core.text']);
  assert.equal(parsed.commands[1].inputPolicy, 'required');
});

test('buildNativePlugin writes empty storageKeys and default platforms', async t => {
  const root = await mkdtemp(join(tmpdir(), 'aw-native-defaults-'));
  t.after(() => rm(root, {recursive: true, force: true}));
  const entry = join(root, 'entry.js');
  const outDir = join(root, 'dist');
  const manifestPath = join(root, 'manifest.json');
  await writeFile(
    entry,
    "export default definePlugin({id: 'dev.example.minimal', name: 'Minimal', permissions: []});",
  );
  const result = await buildNativePlugin({
    entry,
    outDir,
    manifestPath,
    esbuild: {build: async options => writeFile(options.outfile, '')},
  });
  assert.equal(result.manifest.entry, 'dist/plugin.js');
  assert.deepEqual(result.manifest.platforms, ['macos', 'windows']);
  assert.deepEqual(result.manifest.storageKeys, []);
  assert.equal(result.manifest.version, '0.1.0');
});

test('workspace mode prefixes allow empty strings and reject invalid values', () => {
  const source = prefix => `
    export default definePlugin({
      id: 'dev.example.prefix',
      name: 'Prefix',
      permissions: [],
      commands: [workspace('open', {
        title: 'Open',
        inputPolicy: 'none',
        modes: [{id: 'hidden', title: 'Hidden', prefix: ${JSON.stringify(prefix)}}]
      })]
    });
  `;
  const parsed = parseNativeEntry(source(''));
  assert.equal(parsed.commands[0].page.modes[0].prefix, '');
  assert.equal(
    parseNativeEntry(source('x'.repeat(64))).commands[0].page.modes[0].prefix,
    'x'.repeat(64),
  );
  assert.throws(
    () => parseNativeEntry(source('x'.repeat(65))),
    /prefix must be a string up to 64 UTF-8 bytes/,
  );
  assert.throws(
    () => parseNativeEntry(source('模'.repeat(22))),
    /prefix must be a string up to 64 UTF-8 bytes/,
  );
  assert.throws(
    () => parseNativeEntry(source('bad\nprefix')),
    /prefix must be a string up to 64 UTF-8 bytes/,
  );
});

test('static parser rejects duplicate workspace mode and action ids', () => {
  const source = (modes, actions) => `
    export default definePlugin({
      id: 'dev.example.workspace-ids',
      name: 'Workspace IDs',
      permissions: [],
      commands: [workspace('open', {
        title: 'Open',
        inputPolicy: 'none',
        modes: ${JSON.stringify(modes)},
        actions: ${JSON.stringify(actions)}
      })]
    });
  `;
  assert.throws(
    () =>
      parseNativeEntry(
        source(
          [
            {id: 'formula', title: 'Formula', prefix: '$'},
            {id: 'formula', title: 'Again', prefix: '#'},
          ],
          [],
        ),
      ),
    /Duplicate workspace mode id "formula"/,
  );
  assert.throws(
    () =>
      parseNativeEntry(
        source(
          [{id: 'formula', title: 'Formula', prefix: '$'}],
          [
            {id: 'copy', title: 'Copy', kind: 'copyResult'},
            {id: 'copy', title: 'Again', kind: 'plugin'},
          ],
        ),
      ),
    /Duplicate workspace action id "copy"/,
  );
});

test('native HTTPS statically declares exact domains and supports concurrent tasks', async t => {
  const source = nativeSource.replace(
    "'storage.local']",
    "'storage.local', 'network.https']",
  );
  assert.throws(() => parseNativeEntry(source), /networkDomains/);
  const parsed = parseNativeEntry(
    source.replace(
      'permissions: PERMISSIONS,',
      "permissions: PERMISSIONS, networkDomains: ['api.example.com'],",
    ),
  );
  assert.deepEqual(parsed.permissions.at(-1), {
    name: 'network.https',
    domains: ['api.example.com'],
  });
  const calls = [];
  installNativeGlobals(t, {
    call(method, params) {
      calls.push([method, JSON.parse(params)]);
      if (method === 'https.start') return JSON.stringify(calls.length);
      if (method === 'https.wait')
        return JSON.stringify({status: 200, body: '你好'});
      return 'null';
    },
  });
  const request = {method: 'GET', url: 'https://api.example.com/'};
  const first = await startHttps(request);
  assert.deepEqual(await requestHttps(request), {status: 200, body: '你好'});
  await first.cancel();
  await removeStorage('prefs');
  assert.deepEqual(calls, [
    ['https.start', request],
    ['https.start', request],
    ['https.wait', 2],
    ['https.cancel', 1],
    ['storage.remove', {key: 'prefs'}],
  ]);
});
