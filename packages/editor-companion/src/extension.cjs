'use strict';

const vscode = require('vscode');
const {EditorBridgePublisher} = require('./bridge.cjs');

const HEARTBEAT_INTERVAL_MS = 25_000;

let activePublisher = null;

function publishCurrentState(publisher) {
  const report = publisher.buildReport({
    appName: vscode.env.appName,
    uriScheme: vscode.env.uriScheme,
    appRoot: vscode.env.appRoot,
    sessionId: vscode.env.sessionId,
    remoteName: vscode.env.remoteName,
    windowFocused: vscode.window.state.focused,
    workspaceName: vscode.workspace.name,
    workspaceFile: vscode.workspace.workspaceFile,
    workspaceFolders: vscode.workspace.workspaceFolders,
    activeEditorUri: vscode.window.activeTextEditor?.document?.uri,
  });
  if (report) {
    try {
      publisher.publish(report);
    } catch {
      // Never disrupt editor editing flows if the bridge directory is unavailable.
    }
  }
}

function activate(context) {
  const publisher = new EditorBridgePublisher();
  activePublisher = publisher;

  const refresh = () => publishCurrentState(publisher);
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
};
