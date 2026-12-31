'use strict';

const {EditorBridgePublisher} = require('./bridge.cjs');

const HEARTBEAT_INTERVAL_MS = 25_000;

let activePublisher = null;

function getVscode() {
  return require('vscode');
}

function publishCurrentState(publisher, api = getVscode()) {
  const report = publisher.buildReport({
    appName: api.env.appName,
    uriScheme: api.env.uriScheme,
    appRoot: api.env.appRoot,
    sessionId: api.env.sessionId,
    remoteName: api.env.remoteName,
    windowFocused: api.window.state.focused,
    workspaceName: api.workspace.name,
    workspaceFile: api.workspace.workspaceFile,
    workspaceFolders: api.workspace.workspaceFolders,
    activeEditorUri: api.window.activeTextEditor?.document?.uri,
  });
  if (report) {
    try {
      publisher.publish(report);
    } catch {
      publisher.removeSession();
      // Never disrupt editor editing flows if the bridge directory is unavailable.
    }
  } else {
    publisher.removeSession();
  }
}

function activate(context) {
  const vscode = getVscode();
  const publisher = new EditorBridgePublisher();
  activePublisher = publisher;

  const refresh = () => publishCurrentState(publisher, vscode);
  refresh();

  const timer = setInterval(refresh, HEARTBEAT_INTERVAL_MS);
  if (typeof timer.unref === 'function') {
    timer.unref();
  }

  context.subscriptions.push(
    {
      dispose() {
        clearInterval(timer);
        publisher.removeSession();
        if (activePublisher === publisher) {
          activePublisher = null;
        }
      },
    },
    vscode.window.onDidChangeWindowState(refresh),
    vscode.workspace.onDidChangeWorkspaceFolders(refresh),
    vscode.window.onDidChangeActiveTextEditor(refresh),
    vscode.commands.registerCommand(
      'anywhereCompanion.refreshContext',
      refresh,
    ),
  );
}

function deactivate() {
  if (activePublisher) {
    activePublisher.removeSession();
    activePublisher = null;
  }
}

module.exports = {
  activate,
  deactivate,
  publishCurrentState,
};
