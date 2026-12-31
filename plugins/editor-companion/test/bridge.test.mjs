import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import {createRequire} from 'node:module';

const require = createRequire(import.meta.url);
const {
  MAX_WORKSPACE_ROOTS,
  EditorBridgePublisher,
  localFsPath,
  resolveCanonicalBundleId,
  resolveSessionsDirectory,
} = require('../src/bridge.cjs');
const {publishCurrentState} = require('../src/extension.cjs');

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

test('publisher deduplicates and normalizes all roots before enforcing the 32-root cap', () => {
  const tempRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'anywhere-companion-cap-'),
  );
  const sessionsDir = path.join(tempRoot, 'editor-context', 'sessions');
  try {
    const publisher = new EditorBridgePublisher({
      sessionsDirectory: sessionsDir,
      ttlMs: 60_000,
    });
    const baseFolders = Array.from(
      {length: MAX_WORKSPACE_ROOTS},
      (_, index) => ({
        uri: {scheme: 'file', fsPath: `/repos/root-${index}`},
      }),
    );
    const withDuplicatesAndRemote = [
      {uri: {scheme: 'file', fsPath: '/repos/root-0/'}},
      {uri: {scheme: 'vscode-remote', fsPath: '/remote/skip'}},
      ...baseFolders.slice(0, MAX_WORKSPACE_ROOTS - 1),
      {uri: {scheme: 'file', fsPath: '/repos/root-0/./'}},
      baseFolders[MAX_WORKSPACE_ROOTS - 1],
    ];
    const valid = publisher.buildReport({
      appName: 'Visual Studio Code',
      uriScheme: 'vscode',
      sessionId: 'cap-test',
      windowFocused: true,
      workspaceFolders: withDuplicatesAndRemote,
      nowMs: 1_000,
      pid: 3333,
      ppid: 1111,
    });
    assert.ok(valid);
    assert.equal(valid.workspaceRoots.length, MAX_WORKSPACE_ROOTS);
    assert.equal(
      valid.workspaceRoots[MAX_WORKSPACE_ROOTS - 1],
      `/repos/root-${MAX_WORKSPACE_ROOTS - 1}`,
    );
    const publishedPath = publisher.publish(valid);
    assert.ok(publishedPath && fs.existsSync(publishedPath));

    const overflow = publisher.buildReport({
      appName: 'Visual Studio Code',
      uriScheme: 'vscode',
      sessionId: 'cap-test',
      windowFocused: true,
      workspaceFolders: [
        ...baseFolders,
        {uri: {scheme: 'file', fsPath: '/repos/root-0/nested'}},
      ],
      nowMs: 2_000,
      pid: 3333,
      ppid: 1111,
    });
    assert.ok(overflow);
    assert.equal(overflow.unavailableReason, 'too_many_workspace_roots');
    assert.deepEqual(overflow.workspaceRoots, []);
    assert.equal(overflow.workspaceFile, null);
    assert.equal(overflow.activeFilePath, null);
    const overflowPath = publisher.publish(overflow);
    assert.equal(overflowPath, publishedPath);
    const persisted = JSON.parse(fs.readFileSync(publishedPath, 'utf8'));
    assert.equal(persisted.unavailableReason, 'too_many_workspace_roots');

    // Inject a single unlink failure and verify removeSession retries cleanly.
    const originalUnlinkSync = fs.unlinkSync;
    let failOnce = true;
    fs.unlinkSync = target => {
      if (failOnce) {
        failOnce = false;
        const err = new Error('EBUSY');
        err.code = 'EBUSY';
        throw err;
      }
      return originalUnlinkSync(target);
    };
    try {
      publisher.removeSession();
      assert.equal(fs.existsSync(publishedPath), true);
      assert.equal(publisher.lastSessionPath, publishedPath);
      publisher.removeSession();
      assert.equal(fs.existsSync(publishedPath), false);
      assert.equal(publisher.lastSessionPath, null);
    } finally {
      fs.unlinkSync = originalUnlinkSync;
    }
  } finally {
    fs.rmSync(tempRoot, {recursive: true, force: true});
  }
});

test('extension publish failure on unavailable report covers delete-success and delete-failure with retry', () => {
  const tempRoot = fs.mkdtempSync(
    path.join(os.tmpdir(), 'anywhere-companion-ext-'),
  );
  const sessionsDir = path.join(tempRoot, 'editor-context', 'sessions');
  try {
    const publisher = new EditorBridgePublisher({
      sessionsDirectory: sessionsDir,
      ttlMs: 60_000,
    });
    const baseFolders = Array.from(
      {length: MAX_WORKSPACE_ROOTS},
      (_, index) => ({
        uri: {scheme: 'file', fsPath: `/repos/root-${index}`},
      }),
    );
    const makeApi = folders => ({
      env: {
        appName: 'Visual Studio Code',
        uriScheme: 'vscode',
        appRoot: '',
        sessionId: 'win-a',
        remoteName: '',
      },
      window: {
        state: {focused: true},
        activeTextEditor: null,
      },
      workspace: {
        name: 'alpha',
        workspaceFile: null,
        workspaceFolders: folders,
      },
    });

    // Publish initial valid state for Window A.
    publishCurrentState(publisher, makeApi([baseFolders[0]]));
    const sessionPath = publisher.lastSessionPath;
    assert.ok(sessionPath && fs.existsSync(sessionPath));

    // Case 1: Overflow (>32 roots) fails to publish and removeSession also fails ->
    // stale session path is retained for retry on subsequent refresh.
    const originalRenameSync = fs.renameSync;
    const originalUnlinkSync = fs.unlinkSync;
    fs.renameSync = () => {
      throw Object.assign(new Error('EACCES'), {code: 'EACCES'});
    };
    fs.unlinkSync = target => {
      if (target === sessionPath) {
        throw Object.assign(new Error('EBUSY'), {code: 'EBUSY'});
      }
      return originalUnlinkSync(target);
    };
    try {
      publishCurrentState(
        publisher,
        makeApi([
          ...baseFolders,
          {uri: {scheme: 'file', fsPath: '/repos/root-overflow'}},
        ]),
      );
      assert.equal(fs.existsSync(sessionPath), true);
      assert.equal(publisher.lastSessionPath, sessionPath);
    } finally {
      fs.renameSync = originalRenameSync;
      fs.unlinkSync = originalUnlinkSync;
    }

    // Case 2: Subsequent overflow publish still fails, now removeSession succeeds ->
    // stale report is removed and no orphaned .tmp file remains.
    fs.renameSync = () => {
      throw Object.assign(new Error('EACCES'), {code: 'EACCES'});
    };
    try {
      publishCurrentState(
        publisher,
        makeApi([
          ...baseFolders,
          {uri: {scheme: 'file', fsPath: '/repos/root-overflow'}},
        ]),
      );
      assert.equal(fs.existsSync(sessionPath), false);
      assert.equal(publisher.lastSessionPath, null);
      assert.deepEqual(fs.readdirSync(sessionsDir), []);
    } finally {
      fs.renameSync = originalRenameSync;
    }

    // Case 3: Normal workspace switch (/one/api -> /two/api) fails to publish ->
    // stale report for /one/api must be removed instead of lingering for TTL.
    const oneApi = makeApi([{uri: {scheme: 'file', fsPath: '/one/api'}}]);
    oneApi.workspace.name = 'api';
    publishCurrentState(publisher, oneApi);
    const apiSessionPath = publisher.lastSessionPath;
    assert.ok(apiSessionPath && fs.existsSync(apiSessionPath));

    const twoApi = makeApi([{uri: {scheme: 'file', fsPath: '/two/api'}}]);
    twoApi.workspace.name = 'api';
    fs.renameSync = () => {
      throw Object.assign(new Error('EACCES'), {code: 'EACCES'});
    };
    try {
      publishCurrentState(publisher, twoApi);
      assert.equal(fs.existsSync(apiSessionPath), false);
      assert.equal(publisher.lastSessionPath, null);
      assert.deepEqual(fs.readdirSync(sessionsDir), []);
    } finally {
      fs.renameSync = originalRenameSync;
    }
  } finally {
    fs.rmSync(tempRoot, {recursive: true, force: true});
  }
});
