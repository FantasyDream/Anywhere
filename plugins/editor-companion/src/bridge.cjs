'use strict';

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const PROTOCOL_VERSION = 1;
const ADAPTER_ID = 'vscode-companion';
const DEFAULT_TTL_MS = 90_000;
const MAX_WORKSPACE_ROOTS = 32;
const BRIDGE_ENV_DIR = 'ANYWHERE_EDITOR_CONTEXT_DIR';

/**
 * Map a VS Code-compatible host to Anywhere's canonical bundle identifier.
 * Returns `null` for unsupported forks so unrelated editors never impersonate a supported app.
 */
function normalizeLocalRoot(folderPath) {
  if (!folderPath) {
    return null;
  }
  const isWindows =
    /^[a-zA-Z]:[\\/]/.test(folderPath) || folderPath.startsWith('\\\\');
  const mod = isWindows ? path.win32 : path.posix;
  const normalized = mod.normalize(folderPath);
  const parsed = mod.parse(normalized);
  if (normalized === parsed.root) {
    return normalized;
  }
  return normalized.replace(/[\\/]+$/, '');
}

function resolveCanonicalBundleId({
  appName = '',
  uriScheme = '',
  appRoot = '',
} = {}) {
  const scheme = String(uriScheme).trim().toLowerCase();
  const name = String(appName).trim().toLowerCase();
  const root = String(appRoot).trim().toLowerCase();

  if (
    scheme === 'cursor' ||
    name === 'cursor' ||
    root.includes('cursor.app') ||
    (root.includes('resources\\app') && name.includes('cursor'))
  ) {
    return 'com.todesktop.230313mzl4w4u92';
  }
  if (scheme === 'vscode-insiders' || name.includes('insiders')) {
    return 'com.microsoft.VSCodeInsiders';
  }
  if (
    scheme === 'windsurf' ||
    name === 'windsurf' ||
    root.includes('windsurf')
  ) {
    return 'com.exafunction.windsurf';
  }
  if (
    scheme === 'vscodium' ||
    name === 'vscodium' ||
    root.includes('vscodium')
  ) {
    return 'com.vscodium';
  }
  if (
    scheme === 'vscode' ||
    name === 'visual studio code' ||
    name.startsWith('visual studio code')
  ) {
    return 'com.microsoft.VSCode';
  }
  return null;
}

/**
 * Resolve the user-private sessions directory shared with Anywhere.
 */
function resolveSessionsDirectory({
  env = process.env,
  platform = process.platform,
  homeDir = os.homedir(),
} = {}) {
  const override = env?.[BRIDGE_ENV_DIR];
  if (typeof override === 'string') {
    const trimmed = override.trim();
    if (!trimmed) {
      return null;
    }
    const normalized = path.normalize(trimmed);
    const isAbsolute =
      platform === 'win32'
        ? path.win32.isAbsolute(normalized)
        : path.posix.isAbsolute(normalized);
    if (!isAbsolute) {
      return null;
    }
    const parsed = (platform === 'win32' ? path.win32 : path.posix).parse(
      normalized,
    );
    if (normalized === parsed.root) {
      return null;
    }
    const segments = trimmed.split(/[/\\]+/);
    if (segments.includes('..')) {
      return null;
    }
    return trimmed;
  }

  if (platform === 'darwin') {
    if (!homeDir) return null;
    return path.posix.join(
      homeDir,
      'Library',
      'Application Support',
      'Anywhere',
      'editor-context',
      'sessions',
    );
  }
  if (platform === 'win32') {
    const appData =
      env?.APPDATA ||
      (homeDir ? path.win32.join(homeDir, 'AppData', 'Roaming') : '');
    if (!appData) return null;
    return path.win32.join(appData, 'Anywhere', 'editor-context', 'sessions');
  }
  const xdgConfig =
    env?.XDG_CONFIG_HOME ||
    (homeDir ? path.posix.join(homeDir, '.config') : '');
  if (!xdgConfig) return null;
  return path.posix.join(xdgConfig, 'Anywhere', 'editor-context', 'sessions');
}

function sanitizeSessionId(raw) {
  const cleaned = String(raw || '')
    .replace(/[^A-Za-z0-9._-]+/g, '_')
    .slice(0, 128);
  return cleaned || null;
}

function localFsPath(uri) {
  if (!uri || uri.scheme !== 'file' || typeof uri.fsPath !== 'string') {
    return null;
  }
  if (!uri.fsPath || uri.fsPath.includes('\0')) {
    return null;
  }
  return uri.fsPath;
}

class EditorBridgePublisher {
  constructor(options = {}) {
    this.sessionsDirectory =
      options.sessionsDirectory ?? resolveSessionsDirectory();
    this.ttlMs = options.ttlMs ?? DEFAULT_TTL_MS;
    this.focusGeneration = 0;
    this.windowFocused = undefined;
    this.focusedAtMs = null;
    this.focusLostAtMs = null;
    this.lastSessionPath = null;
  }

  updateFocus(focused, nowMs) {
    const nextFocused = Boolean(focused);
    if (this.windowFocused === undefined) {
      this.windowFocused = nextFocused;
      this.focusGeneration += 1;
      if (nextFocused) {
        this.focusedAtMs = nowMs;
        this.focusLostAtMs = null;
      } else {
        this.focusLostAtMs = nowMs;
      }
      return;
    }
    if (this.windowFocused === nextFocused) {
      return;
    }
    this.windowFocused = nextFocused;
    this.focusGeneration += 1;
    if (nextFocused) {
      this.focusedAtMs = nowMs;
      this.focusLostAtMs = null;
    } else {
      this.focusLostAtMs = nowMs;
    }
  }

  buildReport({
    appName,
    uriScheme,
    appRoot,
    sessionId,
    remoteName,
    windowFocused,
    workspaceName,
    workspaceFile,
    workspaceFolders,
    activeEditorUri,
    nowMs = Date.now(),
    pid = process.pid,
    ppid = process.ppid,
  }) {
    const bundleId = resolveCanonicalBundleId({appName, uriScheme, appRoot});
    const safeSessionId = sanitizeSessionId(sessionId);
    if (!bundleId || !safeSessionId || !Number.isInteger(pid) || pid <= 0) {
      return null;
    }
    this.updateFocus(windowFocused, nowMs);
    const roots = [];
    for (const folder of Array.isArray(workspaceFolders)
      ? workspaceFolders
      : []) {
      const folderPath = normalizeLocalRoot(localFsPath(folder?.uri));
      if (folderPath && !roots.includes(folderPath)) {
        roots.push(folderPath);
      }
      if (roots.length > MAX_WORKSPACE_ROOTS) {
        return {
          protocolVersion: PROTOCOL_VERSION,
          adapterId: ADAPTER_ID,
          sessionId: safeSessionId,
          bundleId,
          extensionPid: pid,
          parentPid: Number.isInteger(ppid) && ppid > 0 ? ppid : null,
          windowFocused: this.windowFocused,
          focusGeneration: this.focusGeneration,
          focusedAtMs: this.focusedAtMs,
          focusLostAtMs: this.focusLostAtMs,
          remoteName:
            typeof remoteName === 'string' && remoteName.length > 0
              ? remoteName
              : null,
          workspaceName:
            typeof workspaceName === 'string' && workspaceName.length > 0
              ? workspaceName
              : null,
          workspaceFile: null,
          workspaceRoots: [],
          activeFilePath: null,
          unavailableReason: 'too_many_workspace_roots',
          observedAtMs: nowMs,
          expiresAtMs: nowMs + this.ttlMs,
        };
      }
    }
    return {
      protocolVersion: PROTOCOL_VERSION,
      adapterId: ADAPTER_ID,
      sessionId: safeSessionId,
      bundleId,
      extensionPid: pid,
      parentPid: Number.isInteger(ppid) && ppid > 0 ? ppid : null,
      windowFocused: this.windowFocused,
      focusGeneration: this.focusGeneration,
      focusedAtMs: this.focusedAtMs,
      focusLostAtMs: this.focusLostAtMs,
      remoteName:
        typeof remoteName === 'string' && remoteName.length > 0
          ? remoteName
          : null,
      workspaceName:
        typeof workspaceName === 'string' && workspaceName.length > 0
          ? workspaceName
          : null,
      workspaceFile: localFsPath(workspaceFile),
      workspaceRoots: roots,
      activeFilePath: localFsPath(activeEditorUri),
      observedAtMs: nowMs,
      expiresAtMs: nowMs + this.ttlMs,
    };
  }

  publish(report) {
    if (!this.sessionsDirectory || !report) {
      return null;
    }
    const sessionDir = this.sessionsDirectory;
    if (safeLstat(path.dirname(sessionDir))?.isSymbolicLink()) {
      throw new Error('Refusing symlinked bridge parent directory');
    }
    ensurePrivateDir(sessionDir);

    const target = path.join(sessionDir, `${report.sessionId}.json`);
    const existing = safeLstat(target);
    if (existing && existing.isSymbolicLink()) {
      throw new Error('Refusing to overwrite symlinked bridge session file');
    }
    const temp = path.join(
      sessionDir,
      `.${report.sessionId}.${process.pid}.tmp`,
    );
    const payload = JSON.stringify(report);
    try {
      fs.writeFileSync(temp, payload, {encoding: 'utf8', mode: 0o600});
      if (process.platform !== 'win32') {
        fs.chmodSync(temp, 0o600);
      }
      fs.renameSync(temp, target);
    } catch (error) {
      try {
        fs.unlinkSync(temp);
      } catch {
        // Ignore cleanup failures for temporary files.
      }
      throw error;
    }
    this.lastSessionPath = target;
    return target;
  }

  removeSession() {
    if (!this.lastSessionPath) {
      return;
    }
    const target = this.lastSessionPath;
    try {
      const stat = safeLstat(target);
      if (!stat || stat.isSymbolicLink()) {
        this.lastSessionPath = null;
        return;
      }
      fs.unlinkSync(target);
      this.lastSessionPath = null;
    } catch {
      // Retain lastSessionPath so a subsequent refresh/dispose can retry deletion.
    }
  }
}

function safeLstat(target) {
  try {
    return fs.lstatSync(target);
  } catch (error) {
    if (error && error.code === 'ENOENT') {
      return null;
    }
    throw error;
  }
}

function ensurePrivateDir(dirPath) {
  const existing = safeLstat(dirPath);
  if (existing) {
    if (!existing.isDirectory()) {
      throw new Error(`Expected a bridge directory: ${dirPath}`);
    }
    if (process.platform !== 'win32' && (existing.mode & 0o022) !== 0) {
      throw new Error(
        `Bridge directory must not be writable by other users: ${dirPath}`,
      );
    }
    return;
  }
  fs.mkdirSync(dirPath, {recursive: true, mode: 0o700});
}

module.exports = {
  ADAPTER_ID,
  BRIDGE_ENV_DIR,
  DEFAULT_TTL_MS,
  EditorBridgePublisher,
  MAX_WORKSPACE_ROOTS,
  PROTOCOL_VERSION,
  localFsPath,
  resolveCanonicalBundleId,
  resolveSessionsDirectory,
  sanitizeSessionId,
};
