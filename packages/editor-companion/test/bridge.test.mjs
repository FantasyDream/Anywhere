import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import {createRequire} from 'node:module';

const require = createRequire(import.meta.url);
const {
  EditorBridgePublisher,
  localFsPath,
  resolveCanonicalBundleId,
  resolveSessionsDirectory,
} = require('../src/bridge.cjs');

test('canonical bundle identifiers map Code-family editors and reject unknowns', () => {
  assert.equal(
    resolveCanonicalBundleId({
      appName: 'Visual Studio Code',
      uriScheme: 'vscode',
    }),
    'com.microsoft.VSCode',
  );
  assert.equal(
    resolveCanonicalBundleId({
      appName: 'Visual Studio Code - Insiders',
      uriScheme: 'vscode-insiders',
    }),
    'com.microsoft.VSCodeInsiders',
  );
  assert.equal(
    resolveCanonicalBundleId({appName: 'Cursor', uriScheme: 'cursor'}),
    'com.todesktop.230313mzl4w4u92',
  );
  assert.equal(
    resolveCanonicalBundleId({appName: 'Windsurf', uriScheme: 'windsurf'}),
    'com.exafunction.windsurf',
  );
  assert.equal(
    resolveCanonicalBundleId({appName: 'VSCodium', uriScheme: 'vscodium'}),
    'com.vscodium',
  );
  assert.equal(
    resolveCanonicalBundleId({appName: 'UnknownFork', uriScheme: 'other'}),
    null,
  );
});

test('sessions directory honors OS defaults and validates explicit overrides', () => {
  assert.equal(
    resolveSessionsDirectory({
      env: {},
      platform: 'darwin',
      homeDir: '/Users/alice',
    }),
    '/Users/alice/Library/Application Support/Anywhere/editor-context/sessions',
  );
  assert.equal(
    resolveSessionsDirectory({
      env: {APPDATA: 'C:\\Users\\alice\\AppData\\Roaming'},
      platform: 'win32',
      homeDir: 'C:\\Users\\alice',
    }),
    'C:\\Users\\alice\\AppData\\Roaming\\Anywhere\\editor-context\\sessions',
  );
  assert.equal(
    resolveSessionsDirectory({
      env: {ANYWHERE_EDITOR_CONTEXT_DIR: 'relative/path'},
      platform: 'darwin',
      homeDir: '/Users/alice',
    }),
    null,
  );
  assert.equal(
    resolveSessionsDirectory({
      env: {ANYWHERE_EDITOR_CONTEXT_DIR: '/tmp/../escape'},
      platform: 'darwin',
      homeDir: '/Users/alice',
    }),
    null,
  );
  assert.equal(
    resolveSessionsDirectory({
      env: {ANYWHERE_EDITOR_CONTEXT_DIR: '/tmp/anywhere-bridge'},
      platform: 'darwin',
      homeDir: '/Users/alice',
    }),
    '/tmp/anywhere-bridge',
  );
});

test('publisher tracks focus transitions, keeps multi-root & remote distinct, and cleans up atomically', () => {
  const tempRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'anywhere-companion-'),
  );
  const sessionsDir = path.join(tempRoot, 'editor-context', 'sessions');
  try {
    const publisher = new EditorBridgePublisher({
      sessionsDirectory: sessionsDir,
      ttlMs: 60_000,
    });

    const first = publisher.buildReport({
      appName: 'Cursor',
      uriScheme: 'cursor',
      sessionId: 'session:one/win',
      remoteName: '',
      windowFocused: true,
      workspaceName: 'Workspace (Workspace)',
      workspaceFile: {scheme: 'file', fsPath: '/repos/demo.code-workspace'},
      workspaceFolders: [
        {uri: {scheme: 'file', fsPath: '/repos/alpha'}},
        {uri: {scheme: 'file', fsPath: '/repos/beta'}},
        {uri: {scheme: 'vscode-remote', fsPath: '/remote/gamma'}},
      ],
      activeEditorUri: {scheme: 'file', fsPath: '/repos/beta/src/lib.rs'},
      nowMs: 1_000,
      pid: 2222,
      ppid: 1111,
    });

    assert.equal(first.protocolVersion, 1);
    assert.equal(first.adapterId, 'vscode-companion');
    assert.equal(first.bundleId, 'com.todesktop.230313mzl4w4u92');
    assert.equal(first.windowFocused, true);
    assert.equal(first.focusedAtMs, 1_000);
    assert.equal(first.focusLostAtMs, null);
    assert.equal(first.focusGeneration, 1);
    assert.deepEqual(first.workspaceRoots, ['/repos/alpha', '/repos/beta']);
    assert.equal(first.workspaceFile, '/repos/demo.code-workspace');
    assert.equal(first.activeFilePath, '/repos/beta/src/lib.rs');

    const existingParent = path.dirname(sessionsDir);
    fs.mkdirSync(existingParent, {mode: 0o755});
    if (process.platform !== 'win32') fs.chmodSync(existingParent, 0o755);
    const parentMode = fs.statSync(existingParent).mode & 0o777;
    const publishedPath = publisher.publish(first);
    assert.equal(fs.statSync(existingParent).mode & 0o777, parentMode);
    assert.ok(publishedPath && fs.existsSync(publishedPath));
    if (process.platform !== 'win32') {
      assert.equal(fs.statSync(sessionsDir).mode & 0o777, 0o700);
      assert.equal(fs.statSync(publishedPath).mode & 0o777, 0o600);
    }

    const unfocused = publisher.buildReport({
      appName: 'Cursor',
      uriScheme: 'cursor',
      sessionId: 'session:one/win',
      remoteName: 'ssh-remote',
      windowFocused: false,
      workspaceFolders: [],
      nowMs: 2_500,
      pid: 2222,
      ppid: 1111,
    });
    assert.equal(unfocused.windowFocused, false);
    assert.equal(unfocused.focusGeneration, 2);
    assert.equal(unfocused.focusedAtMs, 1_000);
    assert.equal(unfocused.focusLostAtMs, 2_500);
    assert.equal(unfocused.remoteName, 'ssh-remote');
    assert.equal(
      localFsPath({scheme: 'vscode-remote', fsPath: '/remote'}),
      null,
    );

    publisher.removeSession();
    assert.equal(fs.existsSync(publishedPath), false);
  } finally {
    fs.rmSync(tempRoot, {recursive: true, force: true});
  }
});
